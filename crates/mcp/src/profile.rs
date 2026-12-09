//! A trace's profile as the model reads it: where its time went in code (the functions by their own time and in
//! all, the hottest paths) and where its memory was (the peak, what it kept, the sites that held most). The numbers
//! are the console's Profile tab's, read the same way: a profile that says when its stacks were seen reads in the
//! trace's own time, one with enough of the project's code reads as that code (its frames alone: what a library call
//! of its spent, it spent; the samples that ran none of it one "framework & runtime"), and a site is named by the line
//! of the project's code that led to it.

use crate::compact::{int, ms, text};
use crate::shares;
use crate::split::{self, Split, duration};
use crate::waits;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;

/// Under this share of samples in the project's own code, a profile reads as every frame: there is little of yours.
const OWN_ENOUGH: f64 = 0.1;
/// Frames kept above the first of the project's own, out of what every stack starts with: the middleware around it.
const CONTEXT: usize = 3;
/// The hottest paths shown.
const PATHS: usize = 5;
/// A path's innermost frames shown; the outer ones are a count.
const PATH_FRAMES: usize = 8;
/// The changes `compare` lists, at most.
const CHANGES: usize = 8;
/// What the project's code reads the samples that ran none of it as: the server's, the runtime's, the SDKs'.
const FRAMEWORK: &str = "(framework & runtime)";

/// How to profile a request: what a refusal says.
const HOW: &str = "Make the request again with an `X-Tracepanel-Profile: 1` header (`memory` to count its memory \
    too) or a `tracepanel_profile=1` cookie, or turn on the `profile` setting to profile every trace; then \
    wait_for_trace and get_profile.";

/// What a profile measured: its time, its memory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Cpu,
    Memory,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Memory => "memory",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name {
            "cpu" => Some(Self::Cpu),
            "memory" => Some(Self::Memory),
            _ => None,
        }
    }
}

#[derive(Clone)]
struct Frame<'a> {
    /// Its name; a wait's, named by what was in flight (waits: `waiting · SQL postgresql`).
    function: Cow<'a, str>,
    module: &'a str,
    file: &'a str,
    line: i64,
    /// The line it ran when sampled (an await's, an allocation's), where `line` is where it is defined.
    at_line: Option<i64>,
    in_app: bool,
    waiting: bool,
    /// A share of the trace's time no function's (shares): a call's (`SQL postgresql`, the database's), the
    /// collector's, the framework's; its share's name. The time under it is that share's.
    share: Option<&'static str>,
}

impl Frame<'_> {
    /// `shop/cards.py:42`: where it ran, else where it is defined.
    fn place(&self) -> String {
        if self.file.is_empty() {
            return String::new();
        }
        format!("{}:{}", self.file, self.at_line.unwrap_or(self.line))
    }

    /// A wait the profile named by what was in flight (`waiting · SQL postgresql`): its name says it waits.
    fn named_wait(&self) -> bool {
        self.waiting && self.file.is_empty() && self.function.starts_with("waiting ")
    }

    /// A function in a list, whose it is and where: `build_cards (yours)`, then its file and line.
    fn named(&self) -> String {
        let mut out = self.function.to_string();
        if let Some(share) = self.share {
            if share != self.function {
                out.push_str(&format!(" ({share})"));
            }
        } else if self.named_wait() {
        } else if self.waiting {
            out.push_str(" (waiting)");
        } else if self.in_app {
            out.push_str(" (yours)");
        }
        let place = self.place();
        if !place.is_empty() {
            out.push_str(&format!(" — {place}"));
        }
        out
    }

    /// `build_cards (shop/cards.py:44)`: a step of a path.
    fn step(&self) -> String {
        let place = self.place();
        if place.is_empty() {
            self.function.to_string()
        } else {
            format!("{} ({place})", self.function)
        }
    }

    /// Tracing's own code, never the project's (a span started, an attribute set).
    fn tracing(&self) -> bool {
        !self.in_app && tracepanel_analysis::profiles::tracing(self.module, self.file)
    }

    /// `asyncio.sleep`: a function by its package and name.
    fn called(&self) -> String {
        match self
            .module
            .split('.')
            .next()
            .filter(|root| !root.is_empty())
        {
            Some(root) => format!("{root}.{}", self.function),
            None => self.function.to_string(),
        }
    }
}

/// A frame by all it says, its name owned: how an app's traces' frames are told apart as they merge.
type FrameKey<'a> = (
    String,
    &'a str,
    &'a str,
    i64,
    Option<i64>,
    bool,
    bool,
    Option<&'static str>,
);

/// A stack seen: its frames, outermost first, as indexes; its samples, and the time they stand for.
#[derive(Clone)]
struct Stack {
    frames: Vec<usize>,
    count: i64,
    us: f64,
}

struct Profile<'a> {
    frames: Vec<Frame<'a>>,
    stacks: Vec<Stack>,
    interval: i64,
    samples: i64,
    dropped: i64,
    /// Read in the trace's own time: the profile says when its stacks were seen.
    timed: bool,
    raw: &'a Value,
    /// The frame the samples that ran none of the project's code read as, in its view (FRAMEWORK), last of `frames`.
    outside: usize,
    /// A CPU profile the agent placed on the trace's clock (`spread`, Go's): its samples on the CPU, the rest of the
    /// time it reads waiting off the CPU, not sampled. None for a profile that saw its waits.
    on_cpu: Option<i64>,
    /// A timed profile's stacks as the project's code reads them: each wait named by the calls in flight while it
    /// waited (waits), where `stacks` keeps the frame that waited. None where they are `stacks`.
    named: Option<Vec<Stack>>,
    /// Each frame's index as its function's first: a Python coroutine's frame with the line it awaits at is the
    /// same function as its frame running, one row and one step.
    same: Vec<usize>,
    /// Where the trace's time went, as the console says it (split): its shares, what the profile covers, its samples.
    split: Split,
    /// Read by the trace's time split (split.rs): a timed profile's, or one with no samples, its stacks the split's.
    readable: bool,
    /// Its CPU time an estimate (Go on macOS): an app's, where any of its traces' is.
    estimated: bool,
}

/// A function as the console tells functions apart: its name, where it is defined, whether it waits, its share.
type FunctionKey<'f> = (
    &'f str,
    &'f str,
    &'f str,
    i64,
    bool,
    bool,
    Option<&'static str>,
);

fn function_key<'f>(frame: &'f Frame) -> FunctionKey<'f> {
    (
        &frame.function,
        frame.module,
        frame.file,
        frame.line,
        frame.in_app,
        frame.waiting,
        frame.share,
    )
}

/// Each frame's index as its function's first; the frame without an await's line stands for the function.
fn same_functions(frames: &[Frame]) -> Vec<usize> {
    let mut first: HashMap<FunctionKey, usize> = HashMap::new();
    for (index, frame) in frames.iter().enumerate() {
        let found = first.entry(function_key(frame)).or_insert(index);
        if frames[*found].at_line.is_some() && frame.at_line.is_none() {
            *found = index;
        }
    }
    frames
        .iter()
        .map(|frame| first[&function_key(frame)])
        .collect()
}

/// A wait's frame, named by what it waited for (waits::wait_name).
fn wait_frame<'a>(name: String) -> Frame<'a> {
    Frame {
        function: Cow::Owned(name),
        module: "",
        file: "",
        line: 0,
        at_line: None,
        in_app: false,
        waiting: true,
        share: None,
    }
}

/// The index of a share's frame (`SQL postgresql` of the database's), added to `frames` the first time.
fn share_at(frames: &mut Vec<Frame>, function: String, share: &'static str) -> usize {
    if let Some(at) = frames
        .iter()
        .position(|frame| frame.share == Some(share) && frame.function == function)
    {
        return at;
    }
    frames.push(Frame {
        function: Cow::Owned(function),
        module: "",
        file: "",
        line: 0,
        at_line: None,
        in_app: false,
        waiting: false,
        share: Some(share),
    });
    frames.len() - 1
}

/// The index of the wait frame named `name`, added to `frames` the first time.
fn wait_at(frames: &mut Vec<Frame>, name: String) -> usize {
    if let Some(at) = frames
        .iter()
        .position(|frame| frame.named_wait() && frame.function == name)
    {
        return at;
    }
    frames.push(wait_frame(name));
    frames.len() - 1
}

/// A profile's stacks as the trace's time splits (shares, the console's rule), unrounded: each segment's stacks for
/// its time, a call's, the collector's or the framework's under a frame of that share; `named` (the project's code's
/// view), a wait's frame named by the frame that waited (`waiting · waiter.acquire`). `say` rounds them.
fn split_stacks<'a>(
    segments: &[shares::Segment],
    frames: &mut Vec<Frame<'a>>,
    base: &[Vec<usize>],
    named: bool,
) -> Vec<Stack> {
    let mut order: Vec<Vec<usize>> = Vec::new();
    let mut times: HashMap<Vec<usize>, f64> = HashMap::new();
    for segment in segments {
        let share =
            shares::share_frame(segment).map(|(function, share)| share_at(frames, function, share));
        let Some(stacks) = &segment.stacks else {
            // Time the profile has no samples of is its share's all the same (a call's, the collector's, not
            // profiled), as the strip says it: under that share's frame alone.
            if let Some(share) = share {
                let path = vec![share];
                if !times.contains_key(&path) {
                    order.push(path.clone());
                }
                *times.entry(path).or_default() += segment.to - segment.from;
            }
            continue;
        };
        for &(at, us) in stacks {
            let Some(path) = base.get(at) else { continue };
            let mut path = path.clone();
            let leaf = path
                .last()
                .and_then(|&leaf| frames.get(leaf))
                .map(|leaf| (leaf.waiting, leaf.function.to_string()));
            if let Some(share) = share {
                path.push(share);
            } else if let (true, Some((true, function))) =
                (named && segment.share == shares::WAITING, leaf)
            {
                let label = (function != shares::WAITING).then_some(function);
                path.pop();
                path.push(wait_at(frames, waits::wait_name(label.as_deref())));
            }
            if !times.contains_key(&path) {
                order.push(path.clone());
            }
            *times.entry(path).or_default() += us;
        }
    }
    order
        .into_iter()
        .map(|path| {
            let us = times[&path];
            Stack {
                frames: path,
                count: 0,
                us,
            }
        })
        .collect()
}

/// The share a stack of a split's profile is time of, by its name: its share's frame's, a wait's, else your code's.
fn share_of_stack(frames: &[Frame], stack: &Stack) -> &'static str {
    let leaf = stack.frames.last().and_then(|&leaf| frames.get(leaf));
    match leaf {
        Some(Frame {
            share: Some(share), ..
        }) => share,
        Some(frame) if frame.waiting => shares::label(shares::WAITING),
        _ => shares::label("code"),
    }
}

/// A split's stacks as the split says them (the console's `sayProfile`): each share's stacks rounded to add up to
/// that share's said time, so every sum of them said (a share, a function's own time, all of it) is the split's.
fn say(stacks: Vec<Stack>, frames: &[Frame], split: &Split, interval: f64) -> Vec<Stack> {
    let mut groups: Vec<(&'static str, Vec<Stack>)> = Vec::new();
    for stack in stacks {
        let share = share_of_stack(frames, &stack);
        match groups.iter_mut().find(|(each, _)| *each == share) {
            Some(found) => found.1.push(stack),
            None => groups.push((share, vec![stack])),
        }
    }
    let mut out = Vec::new();
    for (share, list) in groups {
        // At the share's own step: a share said finer than the split (`0.6 ms`) keeps its rows, said as it is.
        let said = split.by_label(share);
        let target = said.map_or(0.0, |said| said.us);
        let step = said.map_or(split.step, |said| said.step);
        let values: Vec<f64> = list
            .iter()
            .map(|stack| (stack.us / interval) * interval)
            .collect();
        let parts = shares::apportion(&values, step, (target / step).round() as i64);
        for (stack, us) in list.into_iter().zip(parts) {
            if us > 0.0 {
                out.push(Stack {
                    frames: stack.frames,
                    count: (us / interval).round() as i64,
                    us,
                });
            }
        }
    }
    out
}

fn frames_of(value: &Value) -> Vec<usize> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|index| index as usize)
        .collect()
}

impl<'a> Profile<'a> {
    fn of(doc: &'a Value) -> Option<Self> {
        let mut profile = Self::read(doc)?;
        if profile.readable {
            let interval = profile.interval as f64;
            let stacks = std::mem::take(&mut profile.stacks);
            profile.stacks = say(stacks, &profile.frames, &profile.split, interval);
            if let Some(named) = profile.named.take() {
                profile.named = Some(say(named, &profile.frames, &profile.split, interval));
            }
        }
        Some(profile)
    }

    /// The profile with its stacks as the split has them, unrounded (`of` rounds them; an app's traces are added up
    /// first, then rounded once).
    fn read(doc: &'a Value) -> Option<Self> {
        let raw = doc.get("profile").filter(|profile| profile.is_object())?;
        let mut frames: Vec<Frame> = raw
            .get("frames")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|frame| Frame {
                function: Cow::Borrowed(text(frame, "function")),
                module: text(frame, "module"),
                file: text(frame, "file"),
                line: int(frame, "line"),
                at_line: frame.get("at_line").and_then(Value::as_i64),
                in_app: frame.get("in_app").and_then(Value::as_bool) == Some(true),
                waiting: frame.get("waiting").and_then(Value::as_bool) == Some(true),
                share: None,
            })
            .collect();
        let outside = frames.len();
        frames.push(Frame {
            function: Cow::Borrowed(FRAMEWORK),
            module: "",
            file: "",
            line: 0,
            at_line: None,
            in_app: false,
            waiting: false,
            share: None,
        });
        let interval = int(raw, "interval_us").max(1);
        let mut stacks: Vec<Stack> = raw
            .get("stacks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|stack| Stack {
                frames: frames_of(&stack["frames"]),
                count: int(stack, "count"),
                us: (int(stack, "count") * interval) as f64,
            })
            .collect();
        let timed = shares::timed(raw);
        let readable = timed || shares::empty(raw);
        let named = if readable {
            let base: Vec<Vec<usize>> = stacks.iter().map(|stack| stack.frames.clone()).collect();
            let segments = shares::segments(doc, &shares::stack_kinds(raw));
            stacks = split_stacks(&segments, &mut frames, &base, false);
            Some(split_stacks(&segments, &mut frames, &base, true))
        } else {
            None
        };
        let on_cpu = (raw.get("spread").and_then(Value::as_bool) == Some(true)).then(|| {
            raw.get("stacks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|stack| {
                    stack["frames"]
                        .as_array()
                        .and_then(|path| path.last())
                        .and_then(Value::as_u64)
                        .and_then(|leaf| raw["frames"].get(leaf as usize))
                        .and_then(|leaf| leaf.get("waiting"))
                        .and_then(Value::as_bool)
                        != Some(true)
                })
                .map(|stack| int(stack, "count"))
                .sum()
        });
        let same = same_functions(&frames);
        Some(Self {
            frames,
            stacks,
            interval,
            samples: int(raw, "samples"),
            dropped: int(raw, "dropped"),
            timed,
            raw,
            outside,
            on_cpu,
            named,
            same,
            split: split::split(doc, None),
            readable,
            estimated: raw.get("estimated_from").is_some(),
        })
    }

    /// Its time as its traces' (`parts`, one app's) added up, as the console merges an app's profiles: each one's
    /// stacks as that trace reads them (its waits named by its own calls, its time off the CPU), their frames once.
    fn take_time(&mut self, parts: Vec<Profile<'a>>, split: Split) {
        let mut frames: Vec<Frame<'a>> = Vec::new();
        let mut index: HashMap<FrameKey<'a>, usize> = HashMap::new();
        let mut intern = |frame: &Frame<'a>| {
            let key = (
                frame.function.to_string(),
                frame.module,
                frame.file,
                frame.line,
                frame.at_line,
                frame.in_app,
                frame.waiting,
                frame.share,
            );
            *index.entry(key).or_insert_with(|| {
                frames.push(frame.clone());
                frames.len() - 1
            })
        };
        let (mut stacks, mut named) = (Vec::new(), Vec::new());
        let any_named = parts.iter().any(|part| part.named.is_some());
        let readable = parts.iter().all(|part| part.readable);
        self.estimated = parts.iter().any(|part| part.estimated);
        for part in &parts {
            let at: Vec<usize> = part.frames.iter().map(&mut intern).collect();
            let remapped = |stack: &Stack| Stack {
                frames: stack
                    .frames
                    .iter()
                    .filter_map(|&each| at.get(each).copied())
                    .collect(),
                ..stack.clone()
            };
            stacks.extend(part.stacks.iter().map(remapped));
            named.extend(
                part.named
                    .as_ref()
                    .unwrap_or(&part.stacks)
                    .iter()
                    .map(remapped),
            );
        }
        let outside = self.frames[self.outside].clone();
        self.outside = intern(&outside);
        self.frames = frames;
        self.stacks = stacks;
        self.named = any_named.then_some(named);
        self.same = same_functions(&self.frames);
        self.readable = readable;
        if readable {
            let interval = self.interval as f64;
            self.stacks = say(
                std::mem::take(&mut self.stacks),
                &self.frames,
                &split,
                interval,
            );
            self.named = self
                .named
                .take()
                .map(|named| say(named, &self.frames, &split, interval));
        }
        self.split = split;
    }

    fn frame(&self, index: usize) -> Option<&Frame<'a>> {
        self.frames.get(index)
    }

    fn total(&self) -> f64 {
        self.stacks.iter().map(|stack| stack.us).sum()
    }

    /// What each stack of `view` (the project's code's, or every frame's, in the order of the stacks they are of) is
    /// of the trace's time, in percent, as the time strip says it: each share's percent (the strip's, largest
    /// remainder) over that share's stacks by their time, so what they add up to reads as the share does. A share's
    /// times are rounded at its own step and the trace's at its, so a percent of the trace's said time would not
    /// (a 3 ms trace's 1.0 ms of SQL is 29% of its 3.4 ms, not 33%). Unreadable by the split: of all its stacks' time.
    fn weights(&self, view: &[Stack]) -> Vec<f64> {
        if !self.readable {
            let total = self.total();
            return view
                .iter()
                .map(|stack| {
                    if total > 0.0 {
                        stack.us * 100.0 / total
                    } else {
                        0.0
                    }
                })
                .collect();
        }
        let exact: Vec<f64> = self.split.shares.iter().map(|share| share.exact).collect();
        let sum: f64 = exact.iter().sum();
        let exact: Vec<f64> = exact
            .iter()
            .map(|us| if sum > 0.0 { us * 100.0 / sum } else { 0.0 })
            .collect();
        let said = shares::apportion(&exact, 1.0, exact.iter().sum::<f64>().round() as i64);
        let sources = self.named.as_ref().unwrap_or(&self.stacks);
        sources
            .iter()
            .zip(view)
            .map(|(source, stack)| {
                let label = share_of_stack(&self.frames, source);
                self.split
                    .shares
                    .iter()
                    .zip(&said)
                    .find(|(share, _)| share.label == label && share.us > 0.0)
                    .map_or(0.0, |(share, percent)| stack.us * percent / share.us)
            })
            .collect()
    }

    fn waits(&self, stack: &Stack) -> bool {
        stack
            .frames
            .last()
            .and_then(|&index| self.frame(index))
            .is_some_and(|frame| frame.waiting)
    }

    fn yours(&self, index: usize) -> bool {
        self.frame(index).is_some_and(|frame| frame.in_app)
    }

    /// Whether the profile reads as the project's code: always where its stacks are the trace's time split (its Your
    /// code is the time strip's split, whatever share is largest); else where that code ran enough of the time.
    fn mostly_yours(&self) -> bool {
        if self.readable {
            return true;
        }
        let yours: i64 = self
            .stacks
            .iter()
            .filter(|stack| stack.frames.iter().any(|&index| self.yours(index)))
            .map(|stack| stack.count)
            .sum();
        yours as f64 >= self.samples as f64 * OWN_ENOUGH
    }

    /// A stack as the project's code sees it: its frames alone, what the library calls they made spent counted to the
    /// innermost of them; its innermost frame too where that waited (a socket, a sleep). A stack without the
    /// project's code, or running tracing's own (a span started), is the framework's and the runtime's (FRAMEWORK):
    /// none of their frames, nor tracing's time, are the project's.
    fn own_frames(&self, frames: &[usize]) -> Vec<usize> {
        let mut kept: Vec<usize> = frames
            .iter()
            .copied()
            .filter(|&index| self.yours(index))
            .collect();
        let leaf = frames.last().copied();
        let inner = leaf.and_then(|leaf| self.frame(leaf));
        match (leaf, inner) {
            // A share's time (a call's, the collector's, the framework's) is that share's, under the frames of the
            // project's that led to it.
            (Some(leaf), Some(frame)) if frame.share.is_some() => kept.push(leaf),
            (Some(leaf), Some(frame)) if frame.waiting && !frame.in_app => kept.push(leaf),
            (_, frame) if kept.is_empty() || frame.is_some_and(Frame::tracing) => {
                kept = vec![self.outside];
            }
            _ => {}
        }
        kept
    }

    /// Every frame, less the library frames every stack starts with (the server, the thread) but the last few.
    fn all_frames(&self) -> Vec<Stack> {
        let Some(first) = self.stacks.first() else {
            return Vec::new();
        };
        let shared = self.stacks[1..]
            .iter()
            .fold(first.frames.len(), |length, stack| {
                let common = first
                    .frames
                    .iter()
                    .zip(&stack.frames)
                    .take_while(|(a, b)| a == b)
                    .count();
                length.min(common)
            });
        let library = first.frames[..shared]
            .iter()
            .position(|&index| self.yours(index))
            .unwrap_or(shared);
        let cut = library.saturating_sub(CONTEXT);
        self.stacks
            .iter()
            .map(|stack| Stack {
                frames: self.functions_of(&stack.frames[cut.min(stack.frames.len())..]),
                ..stack.clone()
            })
            .collect()
    }

    fn own_code(&self) -> Vec<Stack> {
        self.named
            .as_ref()
            .unwrap_or(&self.stacks)
            .iter()
            .map(|stack| Stack {
                frames: self.functions_of(&self.own_frames(&stack.frames)),
                ..stack.clone()
            })
            .collect()
    }

    /// A stack's frames as its functions: a function's frames as one (`same`).
    fn functions_of(&self, frames: &[usize]) -> Vec<usize> {
        frames
            .iter()
            .map(|&index| self.same.get(index).copied().unwrap_or(index))
            .collect()
    }

    /// The stacks as the console opens them: as the project's code when there is enough of it, else every frame.
    fn view(&self) -> (Vec<Stack>, &'static str) {
        if self.mostly_yours() {
            (
                self.own_code(),
                "your code: library calls counted to the function of yours that made them",
            )
        } else {
            (self.all_frames(), "every frame")
        }
    }

    /// The stack that waited most: its frames, the one that waited and the last of the project's in it.
    fn longest_wait(&self) -> Option<(Vec<&Frame<'a>>, Option<&Frame<'a>>)> {
        let stack = self
            .stacks
            .iter()
            .filter(|stack| self.waits(stack))
            .max_by_key(|stack| stack.count)?;
        let frames: Vec<&Frame> = stack
            .frames
            .iter()
            .filter_map(|&index| self.frame(index))
            .collect();
        let own = frames.iter().rev().find(|frame| frame.in_app).copied();
        Some((frames, own))
    }

    /// `asyncio.sleep in send_digest at shop/tasks.py:108`: what the code waited on most, as the app awaited it
    /// where that is known (`await sync_to_async(…)`), in which function of its own.
    fn wait_name(&self) -> Option<String> {
        let (frames, own) = self.longest_wait()?;
        let after = match own {
            Some(own) => {
                let at = frames
                    .iter()
                    .position(|frame| std::ptr::eq(*frame, own))
                    .map_or(0, |at| at + 1);
                &frames[at..]
            }
            None => &frames[..],
        };
        let awaited = after
            .iter()
            .find_map(|frame| match frame.called().as_str() {
                "asgiref.SyncToAsync.__call__" => Some("await sync_to_async(…)".to_owned()),
                "asgiref.AsyncToSync.__call__" => Some("async_to_sync(…)".to_owned()),
                _ => None,
            });
        let what = awaited.or_else(|| frames.last().map(|leaf| leaf.called()))?;
        Some(match own {
            Some(own) => format!("{what} in {} at {}", own.function, own.place()),
            None => what,
        })
    }
}

/// Share of `part` in `whole` as the console writes one (its `percent`): `32%`; neither none nor all never reads as
/// either: `<1%`, `>99%`.
fn share(part: f64, whole: f64) -> String {
    if whole <= 0.0 || part <= 0.0 {
        return "0%".into();
    }
    if part >= whole {
        return "100%".into();
    }
    match ((part / whole) * 100.0).round() {
        0.0 => "<1%".into(),
        100.0 => ">99%".into(),
        rounded => format!("{rounded:.0}%"),
    }
}

/// A percent of the trace's time (`weights`) as the console writes one: `32%`; time that reads as none `<1%`, and
/// short of all `>99%`.
fn percent(said: f64, time: f64) -> String {
    if time <= 0.0 {
        return "0%".into();
    }
    match said.round() {
        0.0 => "<1%".into(),
        100.0 if said < 100.0 - 1e-6 => ">99%".into(),
        whole => format!("{:.0}%", whole.min(100.0)),
    }
}

fn us(time: f64) -> String {
    ms(time.round() as i64)
}

/// Bytes as the console says them: `512 B`, `4.0 KB`, `48 MB`.
pub(crate) fn bytes(size: i64) -> String {
    if size < 0 {
        return format!("−{}", bytes(-size));
    }
    if size < 1024 {
        return format!("{size} B");
    }
    let units = ["KB", "MB", "GB"];
    let unit = (1..=units.len())
        .filter(|&power| size as f64 >= 1024_f64.powi(power as i32))
        .count();
    let value = size as f64 / 1024_f64.powi(unit as i32);
    if value < 10.0 {
        format!("{value:.1} {}", units[unit - 1])
    } else {
        format!("{value:.0} {}", units[unit - 1])
    }
}

/// `+1.2 MB`: what a trace kept, its sign said.
fn signed(size: i64) -> String {
    if size > 0 {
        format!("+{}", bytes(size))
    } else {
        bytes(size)
    }
}

/// Each function's time: its own (it was running) and in all (it or what it called was), a stack counted once.
fn functions(stacks: &[Stack]) -> Vec<(usize, f64, f64)> {
    let mut own: HashMap<usize, f64> = HashMap::new();
    let mut all: HashMap<usize, f64> = HashMap::new();
    for stack in stacks {
        if let Some(&leaf) = stack.frames.last() {
            *own.entry(leaf).or_default() += stack.us;
        }
        let mut seen = stack.frames.clone();
        seen.sort_unstable();
        seen.dedup();
        for index in seen {
            *all.entry(index).or_default() += stack.us;
        }
    }
    let mut rows: Vec<(usize, f64, f64)> = all
        .into_iter()
        .map(|(index, total)| (index, own.get(&index).copied().unwrap_or(0.0), total))
        .collect();
    rows.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then(b.2.total_cmp(&a.2))
            .then(a.0.cmp(&b.0))
    });
    rows
}

/// The stacks merged where they are now alike, the most time first.
fn paths(stacks: &[Stack]) -> Vec<(Vec<usize>, f64)> {
    let mut order: Vec<Vec<usize>> = Vec::new();
    let mut time: HashMap<Vec<usize>, f64> = HashMap::new();
    for stack in stacks {
        if !time.contains_key(&stack.frames) {
            order.push(stack.frames.clone());
        }
        *time.entry(stack.frames.clone()).or_default() += stack.us;
    }
    let mut merged: Vec<(Vec<usize>, f64)> = order
        .into_iter()
        .map(|frames| {
            let us = time[&frames];
            (frames, us)
        })
        .collect();
    merged.sort_by(|a, b| b.1.total_cmp(&a.1));
    merged
}

/// What a trace's profile measured: `cpu`, and `memory` where it counted it.
pub(crate) fn kinds(doc: &Value) -> Vec<&'static str> {
    let Some(profile) = doc.get("profile").filter(|profile| profile.is_object()) else {
        return Vec::new();
    };
    let mut kinds = vec!["cpu"];
    if profile.get("memory").is_some_and(Value::is_object) {
        kinds.push("memory");
    }
    kinds
}

/// Whether a trace's profile measured `kind`.
pub(crate) fn has(doc: &Value, kind: Kind) -> bool {
    let kinds = kinds(doc);
    match kind {
        Kind::Cpu => kinds.contains(&"cpu"),
        Kind::Memory => kinds.contains(&"memory"),
    }
}

/// The profile of `kind`, compact, with its `top` functions or sites; why not, when the trace has none.
pub(crate) fn profile(doc: &Value, kind: Kind, top: usize) -> Result<String, String> {
    read(doc, kind, top, false)
}

/// An app's profiles of `kind` in a chain of calls, compact: one trace's as `profile` reads it, several merged as
/// one (as the console's Profile tab adds an app's traces up). None when none of them measured it.
pub(crate) fn app_profile(docs: &[&Value], kind: Kind, top: usize) -> Option<String> {
    let measured: Vec<&Value> = docs.iter().copied().filter(|doc| has(doc, kind)).collect();
    match measured.as_slice() {
        [] => None,
        [one] => read(one, kind, top, false).ok(),
        several => {
            let doc = merged(several);
            if kind == Kind::Memory {
                return read(&doc, kind, top, true).ok();
            }
            let mut profile = Profile::of(&doc)?;
            let split = split::app_split(
                &several
                    .iter()
                    .map(|doc| (*doc, None))
                    .collect::<Vec<split::Part>>(),
            );
            profile.take_time(
                several
                    .iter()
                    .filter_map(|doc| Profile::read(doc))
                    .collect(),
                split,
            );
            Some(cpu(&profile, top, true))
        }
    }
}

fn read(doc: &Value, kind: Kind, top: usize, merged: bool) -> Result<String, String> {
    let id = text(doc, "id");
    let Some(profile) = Profile::of(doc) else {
        return Err(format!("Trace {id} has no profile. {HOW}"));
    };
    match kind {
        Kind::Cpu => Ok(cpu(&profile, top, merged)),
        Kind::Memory => match profile
            .raw
            .get("memory")
            .filter(|memory| memory.is_object())
        {
            Some(memory) => Ok(memory_of(&profile, memory, top, merged)),
            None => Err(format!(
                "Trace {id} has a CPU profile but its memory wasn't counted. Make the request again with an \
                 `X-Tracepanel-Profile: memory` header or a `tracepanel_profile=memory` cookie (the \
                 `profile_memory` setting counts every profiled trace's); then wait_for_trace and get_profile."
            )),
        },
    }
}

/// A frame's index in `frames` (added when it isn't there yet, by all it says).
fn interned(frames: &mut Vec<Value>, seen: &mut HashMap<String, usize>, frame: &Value) -> usize {
    *seen.entry(frame.to_string()).or_insert_with(|| {
        frames.push(frame.clone());
        frames.len() - 1
    })
}

/// A stack of one profile (indexes into its own frames) as indexes into the merged frames.
fn remapped(
    frames: &mut Vec<Value>,
    seen: &mut HashMap<String, usize>,
    own: &[Value],
    stack: &Value,
) -> Vec<usize> {
    frames_of(stack)
        .into_iter()
        .filter_map(|at| own.get(at))
        .map(|frame| interned(frames, seen, frame))
        .collect()
}

/// Counts added up by stack, in the order the stacks were first seen.
#[derive(Default)]
struct Summed {
    order: Vec<Vec<usize>>,
    counts: HashMap<Vec<usize>, Vec<i64>>,
}

impl Summed {
    fn add(&mut self, stack: Vec<usize>, counts: &[i64]) {
        match self.counts.get_mut(&stack) {
            Some(seen) => seen
                .iter_mut()
                .zip(counts)
                .for_each(|(seen, more)| *seen += more),
            None => {
                self.counts.insert(stack.clone(), counts.to_vec());
                self.order.push(stack);
            }
        }
    }

    fn rows(&self) -> impl Iterator<Item = (&Vec<usize>, &Vec<i64>)> {
        self.order.iter().map(|stack| (stack, &self.counts[stack]))
    }
}

/// Several memories' numbers as one: what they kept and allocated added up, the peak the largest of one of them
/// (they ran apart, each from its own start), what all of them say alike.
fn memory_numbers(memories: &[&Value]) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    let peak = memories.iter().map(|memory| int(memory, "peak")).max();
    out.insert("peak".into(), Value::from(peak.unwrap_or(0)));
    out.insert(
        "net".into(),
        Value::from(
            memories
                .iter()
                .map(|memory| int(memory, "net"))
                .sum::<i64>(),
        ),
    );
    let allocated: Option<i64> = memories
        .iter()
        .map(|memory| memory.get("allocated").and_then(Value::as_i64))
        .sum();
    if let Some(allocated) = allocated {
        out.insert("allocated".into(), Value::from(allocated));
    }
    let at = text(memories[0], "sites_at");
    if !at.is_empty() && memories.iter().all(|memory| text(memory, "sites_at") == at) {
        out.insert("sites_at".into(), Value::from(at));
    }
    if memories
        .iter()
        .any(|memory| memory.get("shared").and_then(Value::as_bool) == Some(true))
    {
        out.insert("shared".into(), Value::Bool(true));
    }
    out
}

/// Several traces' profiles of one app as one, in a trace document of their time added up: their frames once,
/// their stacks' samples and their memory's sites added up by stack, their collections too. Untimed: when each stack
/// was seen is each trace's own.
fn merged(docs: &[&Value]) -> Value {
    let mut frames: Vec<Value> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let (mut stacks, mut sites) = (Summed::default(), Summed::default());
    let mut memories: Vec<&Value> = Vec::new();
    let (mut samples, mut dropped, mut collections, mut paused) = (0, 0, 0, 0);
    for doc in docs {
        let raw = &doc["profile"];
        let own = raw["frames"].as_array().map_or(&[][..], Vec::as_slice);
        for stack in raw["stacks"].as_array().into_iter().flatten() {
            let at = remapped(&mut frames, &mut seen, own, &stack["frames"]);
            stacks.add(at, &[int(stack, "count")]);
        }
        if let Some(memory) = raw.get("memory").filter(|memory| memory.is_object()) {
            memories.push(memory);
            for site in memory["sites"].as_array().into_iter().flatten() {
                let at = remapped(&mut frames, &mut seen, own, &site["frames"]);
                sites.add(at, &[int(site, "bytes"), int(site, "count")]);
            }
        }
        samples += int(raw, "samples");
        dropped += int(raw, "dropped");
        collections += int(&raw["gc"], "collections");
        paused += int(&raw["gc"], "pause_us");
    }
    let mut profile = serde_json::json!({
        "interval_us": int(&docs[0]["profile"], "interval_us"),
        "samples": samples,
        "dropped": dropped,
        "frames": frames,
        "stacks": stacks.rows().map(|(frames, counts)| serde_json::json!({"frames": frames, "count": counts[0]})).collect::<Vec<_>>(),
    });
    if !memories.is_empty() {
        let mut memory = memory_numbers(&memories);
        let mut listed: Vec<Value> = sites
            .rows()
            .map(|(frames, counts)| serde_json::json!({"frames": frames, "bytes": counts[0], "count": counts[1]}))
            .collect();
        listed.sort_by_key(|site| std::cmp::Reverse(int(site, "bytes")));
        memory.insert("sites".into(), Value::Array(listed));
        profile["memory"] = Value::Object(memory);
    }
    if collections > 0 {
        profile["gc"] = serde_json::json!({"collections": collections, "pause_us": paused});
    }
    let duration: i64 = docs.iter().map(|doc| int(doc, "duration")).sum();
    // The first trace's attributes: one app's, its language the same.
    let attrs = docs.first().and_then(|doc| doc.get("attrs")).cloned();
    serde_json::json!({"id": "", "duration": duration, "attrs": attrs, "profile": profile})
}

/// `GC: 3 collections, 12 ms paused`, when the profile counted any.
fn gc_line(raw: &Value) -> Option<String> {
    let gc = raw.get("gc")?;
    let collections = int(gc, "collections");
    (collections > 0).then(|| {
        format!(
            "GC: {} {}, {} paused",
            collections,
            if collections == 1 {
                "collection"
            } else {
                "collections"
            },
            ms(int(gc, "pause_us"))
        )
    })
}

fn cpu(profile: &Profile, top: usize, merged: bool) -> String {
    let split = &profile.split;
    let what = if merged { "the traces'" } else { "the trace's" };
    // An estimate, as the console's head says it: "≈ 103 ms".
    let about = if profile.estimated { "≈ " } else { "" };
    let mut out = vec![format!(
        "CPU profile: {about}{} profiled of {} · {}",
        split.covered,
        if merged {
            split.of_what()
        } else {
            format!("{what} {}", split.time)
        },
        split.sampled.as_deref().unwrap_or_default(),
    )];
    if !split.shares.is_empty() {
        let parts: Vec<String> = split
            .shares
            .iter()
            .map(|share| format!("{} {} ({})", share.label, share.time, share.percent))
            .collect();
        out.push(format!(
            "time by share (as the time strip says it): {}",
            parts.join(" · ")
        ));
    }
    if let Some(waiting) = split.by_label(shares::label(shares::WAITING)) {
        let what = if profile.on_cpu.is_some() {
            ", off the CPU (a lock, a channel, a timer, a call; not sampled)"
        } else {
            " (a sleep, a socket, a lock, the event loop: not computing)"
        };
        let mut line = format!("waiting{what}: {} ({})", waiting.time, waiting.percent);
        if let Some(name) = profile.wait_name().filter(|_| profile.on_cpu.is_none()) {
            line.push_str(&format!(", most in {name}"));
        }
        out.push(line);
    }
    if profile.dropped > 0 {
        out.push(format!(
            "not sampled: {} (other traces ran on the same thread){}",
            duration((profile.dropped * profile.interval) as f64),
            if profile.timed {
                ", filled in from the samples around it"
            } else {
                ""
            }
        ));
    }
    if profile.estimated {
        out.push("estimated: macOS hands the profiler's samples out unevenly, so each is weighed: the times are approximate".into());
    }
    out.extend(gc_line(profile.raw));
    let mut notes = format!(
        "note: a sample every {}: a function that ran for less may be missed or miscounted.",
        duration(profile.interval as f64)
    );
    if profile.raw.get("memory").is_some_and(Value::is_object) {
        notes.push_str(
            " Its memory was counted too, which slows the code down: these times are higher than without it.",
        );
    }
    out.push(notes);
    if split.samples == 0 && profile.stacks.iter().all(|stack| stack.frames.len() <= 1) {
        out.push(format!(
            "\nNo samples: the trace was over before the profiler saw its code (one sample every {}); its time by share is its spans'.",
            duration(profile.interval as f64)
        ));
        return out.join("\n");
    }

    let (view, seen_as) = profile.view();
    // Not profiled is a share of the time (the code's before the first sample), no function: the share line says it.
    let function = |index: usize| {
        profile
            .frame(index)
            .filter(|frame| frame.share != Some(shares::label(shares::NOT_PROFILED)))
    };
    let weights = profile.weights(&view);
    let (view, weighed): (Vec<Stack>, Vec<Stack>) = view
        .into_iter()
        .zip(weights)
        .filter(|(stack, _)| {
            stack
                .frames
                .last()
                .is_some_and(|&leaf| function(leaf).is_some())
        })
        .map(|(stack, percent)| {
            let weighed = Stack {
                us: percent,
                ..stack.clone()
            };
            (stack, weighed)
        })
        .unzip();
    let rows = functions(&view);
    // Each function's percents of the trace, as its stacks' are: its own ones adding up as the strip's shares do.
    let percents: HashMap<usize, (f64, f64)> = functions(&weighed)
        .into_iter()
        .map(|(index, own, all)| (index, (own, all)))
        .collect();
    let own_percents: Vec<f64> = rows
        .iter()
        .map(|(index, ..)| percents.get(index).map_or(0.0, |percent| percent.0))
        .collect();
    let own_said = shares::apportion(
        &own_percents,
        1.0,
        own_percents.iter().sum::<f64>().round() as i64,
    );
    let mut by_self = vec![format!("\nfunctions by self time ({seen_as}):")];
    by_self.extend(
        rows.iter()
            .zip(own_said)
            .filter(|((_, own, _), _)| *own > 0.0)
            .take(top)
            .filter_map(|(&(index, own, all), said)| {
                let frame = function(index)?;
                Some(format!(
                    "  {}  {}  {} · total {}",
                    duration(own),
                    percent(said, own),
                    frame.named(),
                    duration(all)
                ))
            }),
    );
    out.extend(by_self);

    let mut by_total = rows.clone();
    // A tie is a caller and what it called: the caller (less of its own) first.
    by_total.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then(a.1.total_cmp(&b.1))
            .then(a.0.cmp(&b.0))
    });
    out.push("\nfunctions by total time:".into());
    out.extend(by_total.iter().take(top).filter_map(|&(index, own, all)| {
        let frame = function(index)?;
        let said = percents.get(&index).map_or(0.0, |percent| percent.1);
        Some(format!(
            "  {}  {}  {} · self {}",
            duration(all),
            percent(said, all),
            frame.named(),
            duration(own)
        ))
    }));

    out.push("\nhottest paths (outermost first):".into());
    // The paths' percents, adding up as the strip's shares do too.
    let weighed_paths = paths(&weighed);
    let path_said = shares::apportion(
        &weighed_paths
            .iter()
            .map(|(_, said)| *said)
            .collect::<Vec<_>>(),
        1.0,
        weighed_paths
            .iter()
            .map(|(_, said)| said)
            .sum::<f64>()
            .round() as i64,
    );
    let path_percents: HashMap<Vec<usize>, f64> = weighed_paths
        .into_iter()
        .map(|(frames, _)| frames)
        .zip(path_said)
        .collect();
    for (frames, time) in paths(&view).into_iter().take(PATHS) {
        let said = path_percents.get(&frames).copied().unwrap_or(0.0);
        let steps: Vec<String> = frames
            .iter()
            .filter_map(|&index| profile.frame(index))
            .map(Frame::step)
            .collect();
        let skip = steps.len().saturating_sub(PATH_FRAMES);
        let mut path = steps[skip..].join(" → ");
        if skip > 0 {
            path = format!("… {skip} outer frames → {path}");
        }
        out.push(format!(
            "  {}  {}  {path}",
            duration(time),
            percent(said, time)
        ));
    }
    out.join("\n")
}

/// A site as its list says it: the function that allocated, and the line of the project's code that led there.
struct Site<'a> {
    bytes: i64,
    count: i64,
    allocated: &'a Frame<'a>,
    own: &'a Frame<'a>,
}

impl Site<'_> {
    /// The line of the project's code that led to the site, then the library function that allocated, if another.
    fn named(&self) -> String {
        if std::ptr::eq(self.allocated, self.own) {
            return self.own.named();
        }
        format!(
            "{} · allocated in {}",
            self.own.named(),
            self.allocated.named()
        )
    }
}

/// The sites with bytes, largest first; one whose frames the profile doesn't have is left out.
fn sites<'a>(profile: &'a Profile<'a>, memory: &Value) -> Vec<Site<'a>> {
    let mut sites: Vec<Site> = memory
        .get("sites")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|site| int(site, "bytes") > 0)
        .filter_map(|site| {
            let frames: Vec<&Frame> = frames_of(&site["frames"])
                .into_iter()
                .filter_map(|index| profile.frame(index))
                .collect();
            let allocated = *frames.last()?;
            let own = frames
                .iter()
                .rev()
                .find(|frame| frame.in_app)
                .copied()
                .unwrap_or(allocated);
            Some(Site {
                bytes: int(site, "bytes"),
                count: int(site, "count"),
                allocated,
                own,
            })
        })
        .collect();
    sites.sort_by_key(|site| std::cmp::Reverse(site.bytes));
    sites
}

fn memory_of(profile: &Profile, memory: &Value, top: usize, merged: bool) -> String {
    let mut facts = vec![
        format!(
            "memory profile: peak {}{} above where it started",
            bytes(int(memory, "peak")),
            if merged {
                " (one trace's, the largest)"
            } else {
                ""
            }
        ),
        format!("net {}", signed(int(memory, "net"))),
    ];
    if let Some(allocated) = memory.get("allocated").and_then(Value::as_i64) {
        facts.push(format!("{} allocated in all", bytes(allocated)));
    }
    let mut out = vec![facts.join(" · ")];
    out.extend(gc_line(profile.raw));
    if text(memory, "sites_at") == "end" {
        out.push(format!(
            "note: the sites are where the memory was at {} end, not at its peak.",
            if merged {
                "each trace's"
            } else {
                "the trace's"
            }
        ));
    }
    if memory.get("shared").and_then(Value::as_bool) == Some(true) {
        out.push(
            "note: other traces ran in the process meanwhile: these numbers include what they allocated.".into(),
        );
    }
    out.push(
        "note: counting memory slows the code down (Python's tracemalloc, a short request several times over; \
         Node's heap sampler less, and a full GC after the response): compare times on traces profiled without it."
            .into(),
    );
    let sites = sites(profile, memory);
    if sites.is_empty() {
        out.push("\nNo allocation sites were recorded.".into());
        return out.join("\n");
    }
    let all: i64 = sites.iter().map(|site| site.bytes).sum();
    let at = if text(memory, "sites_at") == "end" {
        "at the end"
    } else {
        "at the peak"
    };
    let shown = sites.len().min(top);
    out.push(format!(
        "\nallocation sites {at} ({shown} of {}, {} in all, largest first; ×: allocations counted):",
        sites.len(),
        bytes(all)
    ));
    out.extend(sites.iter().take(top).map(|site| {
        format!(
            "  {}  {}  ×{}  {}",
            bytes(site.bytes),
            share(site.bytes as f64, all as f64),
            site.count,
            site.named()
        )
    }));
    out.join("\n")
}

/// The functions' own time, by what names them in both traces: its name and where it is defined.
fn self_times(profile: &Profile) -> (Vec<(String, f64)>, f64) {
    let mut times: Vec<(String, f64)> = Vec::new();
    let stacks = profile.own_code();
    for (index, own, _) in functions(&stacks) {
        let Some(frame) = profile.frame(index) else {
            continue;
        };
        let key = if frame.file.is_empty() {
            frame.function.to_string()
        } else {
            format!("{} ({}:{})", frame.function, frame.file, frame.line)
        };
        match times.iter_mut().find(|(name, _)| *name == key) {
            Some((_, time)) => *time += own,
            None => times.push((key, own)),
        }
    }
    (times, profile.total())
}

/// The bytes at each site, by its name.
fn site_bytes(profile: &Profile, memory: &Value) -> Vec<(String, i64)> {
    let mut found: Vec<(String, i64)> = Vec::new();
    for site in sites(profile, memory) {
        let key = site.named();
        match found.iter_mut().find(|(name, _)| *name == key) {
            Some((_, size)) => *size += site.bytes,
            None => found.push((key, site.bytes)),
        }
    }
    found
}

/// The biggest changes from `old` to `new`, by name: `name: before → after`.
fn changes<T: Copy + Default + PartialEq>(
    old: &[(String, T)],
    new: &[(String, T)],
    size: impl Fn(T) -> f64,
    say: impl Fn(T) -> String,
    least: f64,
) -> Vec<String> {
    let find = |list: &[(String, T)], key: &str| {
        list.iter()
            .find(|(name, _)| name == key)
            .map_or_else(T::default, |(_, value)| *value)
    };
    let mut names: Vec<&String> = old.iter().map(|(name, _)| name).collect();
    names.extend(
        new.iter()
            .map(|(name, _)| name)
            .filter(|name| !old.iter().any(|(old, _)| old == *name)),
    );
    let mut found: Vec<(f64, String)> = names
        .into_iter()
        .filter_map(|name| {
            let (was, now) = (find(old, name), find(new, name));
            let delta = size(now) - size(was);
            (delta.abs() >= least && delta != 0.0)
                .then(|| (delta, format!("  {name}: {} → {}", say(was), say(now))))
        })
        .collect();
    found.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    found
        .into_iter()
        .take(CHANGES)
        .map(|(_, line)| line)
        .collect()
}

/// What changed in the two traces' profiles: the time and the functions whose own time changed most, the memory's
/// peak and the sites that changed most. `None` when neither trace was profiled.
pub(crate) fn compare(before: &Value, after: &Value) -> Option<String> {
    let (old, new) = match (Profile::of(before), Profile::of(after)) {
        (None, None) => return None,
        (Some(_), None) => {
            return Some(
                "profile: only the before trace was profiled; profile the after one too to compare (an \
                 `X-Tracepanel-Profile: 1` header)."
                    .into(),
            );
        }
        (None, Some(_)) => {
            return Some(
                "profile: only the after trace was profiled; profile the before one too to compare (an \
                 `X-Tracepanel-Profile: 1` header)."
                    .into(),
            );
        }
        (Some(old), Some(new)) => (old, new),
    };
    let waited = |profile: &Profile| -> f64 {
        profile
            .stacks
            .iter()
            .filter(|stack| profile.waits(stack))
            .map(|stack| stack.us)
            .sum()
    };
    let (old_times, old_total) = self_times(&old);
    let (new_times, new_total) = self_times(&new);
    let mut out = vec![format!(
        "profile: {} → {} profiled, of which waiting {} → {}",
        us(old_total),
        us(new_total),
        us(waited(&old)),
        us(waited(&new))
    )];
    let least = old_total.max(new_total) / 100.0;
    let lines = changes(&old_times, &new_times, |time| time, us, least);
    if !lines.is_empty() {
        out.push("functions whose self time changed most:".into());
        out.extend(lines);
    }

    let memory = |profile: &Profile| -> Option<Value> {
        profile
            .raw
            .get("memory")
            .filter(|memory| memory.is_object())
            .cloned()
    };
    match (memory(&old), memory(&new)) {
        (Some(was), Some(now)) => {
            out.push(format!(
                "memory: peak {} → {}, net {} → {}",
                bytes(int(&was, "peak")),
                bytes(int(&now, "peak")),
                signed(int(&was, "net")),
                signed(int(&now, "net"))
            ));
            let (old_sites, new_sites) = (site_bytes(&old, &was), site_bytes(&new, &now));
            let largest = old_sites
                .iter()
                .chain(&new_sites)
                .map(|(_, size)| *size)
                .max()
                .unwrap_or(0);
            let lines = changes(
                &old_sites,
                &new_sites,
                |size| size as f64,
                bytes,
                largest as f64 / 100.0,
            );
            if !lines.is_empty() {
                out.push("allocation sites that changed most:".into());
                out.extend(lines);
            }
        }
        (Some(_), None) => out.push(
            "note: only the before trace counted its memory, which slows the code down: its times are higher for it."
                .into(),
        ),
        (None, Some(_)) => out.push(
            "note: only the after trace counted its memory, which slows the code down: its times are higher for it."
                .into(),
        ),
        (None, None) => {}
    }
    Some(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A trace of one app with its memory: a site in build_cards, its peak and where the sites were taken.
    fn traced(peak: i64, at: &str) -> Value {
        let frame = |function: &str, file: &str, line: i64| json!({"function": function, "module": "", "file": file, "line": line, "in_app": true});
        json!({"id": "T", "start": 0, "duration": 20_000, "spans": [{"id": "r", "parent_id": null, "kind": "view",
            "name": "sales", "start": 0, "duration": 20_000, "status": "ok", "attrs": {}}], "profile": {
            "interval_us": 1000, "samples": 2,
            "frames": [frame("sales", "reports/views.py", 18), frame("build_cards", "reports/cards.py", 40)],
            "stacks": [{"frames": [0, 1], "count": 2}],
            "memory": {"peak": peak, "net": 1_024, "allocated": 2_048, "sites_at": at,
                       "sites": [{"frames": [0, 1], "bytes": 1_048_576, "count": 2}]},
        }})
    }

    #[test]
    fn an_apps_traces_add_up_as_one_memory() {
        let (one, two) = (traced(2_097_152, "end"), traced(3_145_728, "peak"));

        let answer = app_profile(&[&one, &two], Kind::Memory, 5).unwrap();

        assert_eq!(
            answer,
            "memory profile: peak 3.0 MB (one trace's, the largest) above where it started · net +2.0 KB · 4.0 KB \
             allocated in all
note: counting memory slows the code down (Python's tracemalloc, a short request several times over; Node's heap \
             sampler less, and a full GC after the response): compare times on traces profiled without it.

allocation sites at the peak (1 of 1, 2.0 MB in all, largest first; ×: allocations counted):
  2.0 MB  100%  ×4  build_cards (yours) — reports/cards.py:40"
        );
    }

    #[test]
    fn an_apps_traces_add_up_as_one_cpu_profile() {
        let (one, two) = (traced(0, "peak"), traced(0, "peak"));

        let answer = app_profile(&[&one, &two], Kind::Cpu, 5).unwrap();

        assert!(
            answer.starts_with(
                "CPU profile: 40 ms profiled of the traces' 40 ms · 4 samples, one every 1 ms\ntime by share (as the time strip says it): Your code 40 ms (100%)"
            ),
            "{answer}"
        );
        assert_eq!(app_profile(&[], Kind::Cpu, 5), None);
    }

    /// A Node task's samples as tracepanel-js sends them: one in the job's own code under the worker's and the
    /// runtime's frames, one in the runtime and OpenTelemetry's code alone.
    fn node_task() -> Value {
        let frame = |function: &str, file: &str, in_app: bool| json!({"function": function, "module": null, "file": file, "line": 1, "in_app": in_app});
        json!({"id": "T", "duration": 10_000, "profile": {
            "interval_us": 1000, "samples": 10,
            "frames": [
                frame("processTicksAndRejections", "node:internal/process/task_queues", false),
                frame("callback", "bullmq/dist/cjs/classes/worker.js", false),
                frame("rankProducts", "worker.ts", true),
                frame("stringify", "", false),
                frame("export", "@opentelemetry/sdk-trace-base/build/src/export/BatchSpanProcessorBase.js", false),
                frame("listOnTimeout", "node:internal/timers", false),
            ],
            "stacks": [{"frames": [0, 1, 2, 3], "count": 6}, {"frames": [5, 4, 3], "count": 4}],
        }})
    }

    #[test]
    fn your_code_is_the_apps_frames_alone_a_stack_without_them_the_framework_and_runtimes() {
        let doc = node_task();
        let profile = Profile::of(&doc).unwrap();

        let stacks: Vec<Vec<&str>> = profile
            .own_code()
            .iter()
            .map(|stack| {
                stack
                    .frames
                    .iter()
                    .map(|&index| &*profile.frames[index].function)
                    .collect()
            })
            .collect();

        assert_eq!(
            stacks,
            vec![vec!["rankProducts"], vec!["(framework & runtime)"]]
        );
    }

    /// A Next.js request's samples as tracepanel-js sends them (the route's handler, its helper, pg and
    /// OpenTelemetry's span processor under it; Next's error inspection; the runtime's timers and files).
    fn next_request() -> Value {
        let frame = |function: &str, file: &str, in_app: bool| json!({"function": function, "module": null, "file": file, "line": 1, "in_app": in_app});
        json!({"id": "N", "duration": 10_000, "profile": {
            "interval_us": 1000, "samples": 10,
            "frames": [
                frame("processTicksAndRejections", "node:internal/process/task_queues", false),
                frame("runMicrotasks", "", false),
                frame("GET", "app/api/catalog/products/route.ts", true),
                frame("card", "lib/catalog.ts", true),
                frame("query", "pg-pool/index.js", false),
                frame("connect", "@opentelemetry/instrumentation-pg/build/src/instrumentation.js", false),
                frame("startSpan", "@opentelemetry/sdk-trace/build/src/Tracer.js", false),
                frame("onStart", "@opentelemetry/sdk-trace/build/src/MultiSpanProcessor.js", false),
                frame("prepareUnsourcemappedStackTrace", "next/dist/server/patch-error-inspect.js", false),
                frame("readFileSync", "node:fs", false),
            ],
            "stacks": [
                {"frames": [0, 1, 2, 3, 4, 5, 6, 7], "count": 4},
                {"frames": [0, 1, 2, 3, 8], "count": 3},
                {"frames": [0, 1, 2, 3, 4], "count": 2},
                {"frames": [9], "count": 1},
            ],
        }})
    }

    #[test]
    fn tracings_own_time_is_never_your_code() {
        let doc = next_request();
        let profile = Profile::of(&doc).unwrap();

        let stacks: Vec<(Vec<&str>, i64)> = profile
            .own_code()
            .iter()
            .map(|stack| {
                let names = stack
                    .frames
                    .iter()
                    .map(|&index| &*profile.frames[index].function)
                    .collect();
                (names, stack.count)
            })
            .collect();

        assert_eq!(
            stacks,
            vec![
                (vec!["(framework & runtime)"], 4),
                (vec!["GET", "card"], 3),
                (vec!["GET", "card"], 2),
                (vec!["(framework & runtime)"], 1),
            ]
        );
    }

    /// A Go request's CPU profile as the agent stores it (`schema/waits.json`): 30 ms on the CPU of 99 ms,
    /// spread over the code's own time, the rest of it waiting; its query the database's, as the console reads it.
    #[test]
    fn a_go_profile_is_spread_over_its_code_the_rest_waiting() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../../../schema/waits.json")).unwrap();
        let doc = &cases[3]["trace"];

        let read = profile(doc, Kind::Cpu, 3).unwrap();
        let lines: Vec<&str> = read.lines().take(4).collect();

        assert_eq!(
            lines,
            [
                "CPU profile: 99 ms profiled of the trace's 99 ms · 30 samples of CPU time, one every 1 ms, spread evenly over your code's time, the rest of it waiting off the CPU (not sampled)",
                "time by share (as the time strip says it): Your code 28 ms (28%) · Database 20 ms (20%) · External calls 10 ms (10%) · Waiting 41 ms (42%)",
                "waiting, off the CPU (a lock, a channel, a timer, a call; not sampled): 41 ms (42%)",
                "note: a sample every 1 ms: a function that ran for less may be missed or miscounted.",
            ]
        );
    }

    /// A short Go request from macOS, its CPU profile estimated and spread at ingest: each share's time is said at its
    /// own step and the trace's at its (3 ms of 3.45), so the functions' percents are the strip's, not of the 3 ms:
    /// its query reads as the strip's Database (28%, not 30%), and their own times add up to no more than all of it.
    #[test]
    fn an_estimated_go_profiles_functions_add_up_as_the_strip() {
        let span = |id: &str, parent: Option<&str>, kind: &str, start: i64, duration: i64| {
            json!({"id": id, "parent_id": parent, "kind": kind, "name": format!("{kind} {id}"), "start": start,
                   "duration": duration, "status": "ok", "attrs": {"db.system": "sqlite"}})
        };
        let doc = json!({"id": "E", "kind": "http", "name": "GET /products", "start": 0, "duration": 3_450,
        "status": "ok", "attrs": {"telemetry.sdk.language": "go"}, "logs": [], "errors": [], "links": [],
        "issues": [], "spans": [
            span("r", None, "http", 0, 3_450),
            span("v", Some("r"), "view", 300, 3_000),
            span("q1", Some("v"), "sql", 700, 600),
            span("q2", Some("v"), "sql", 2_000, 350),
        ],
        "profile": {
            "interval_us": 1000, "samples": 2, "dropped": 0, "estimated_from": 4,
            "frames": [
                {"function": "(*App).listProducts", "module": "shop", "file": "catalog.go", "line": 113, "in_app": true},
                {"function": "(*App).card", "module": "shop", "file": "catalog.go", "line": 177, "in_app": true},
            ],
            "stacks": [{"frames": [0], "count": 1}, {"frames": [0, 1], "count": 1}],
        }});
        let batch = tracepanel_protocol::Batch {
            frame: serde_json::to_vec(&[doc]).unwrap(),
            max_traces: Some(1),
            thresholds: tracepanel_protocol::Thresholds::default(),
        };
        let mut received = batch.decode().unwrap();
        tracepanel_analysis::apply(&mut received[0], &batch.thresholds);
        let doc: Value = serde_json::from_str(&received[0].doc).unwrap();

        let read = profile(&doc, Kind::Cpu, 10).unwrap();
        let lines: Vec<&str> = read.lines().collect();
        let own: Vec<&str> = lines
            .iter()
            .skip_while(|line| !line.starts_with("functions by self time"))
            .skip(1)
            .take_while(|line| !line.is_empty())
            .copied()
            .collect();
        let added: i64 = own
            .iter()
            .map(|line| {
                let percent = line.split_whitespace().nth(2).unwrap();
                percent
                    .trim_matches(['<', '>', '%'])
                    .parse::<i64>()
                    .unwrap()
            })
            .sum();

        assert_eq!(
            lines[..2],
            [
                "CPU profile: ≈ 3 ms profiled of the trace's 3 ms · CPU time estimated from 4 samples (macOS hands the profiler's samples out unevenly, so each is weighed), spread evenly over your code's time, the rest of it waiting off the CPU (not sampled)",
                "time by share (as the time strip says it): Your code 1 ms (36%) · Database 0.9 ms (28%) · Waiting 1 ms (36%)",
            ]
        );
        assert_eq!(
            own,
            [
                "  1 ms  36%  (*App).listProducts (yours) — catalog.go:113 · total 1 ms",
                "  1 ms  36%  waiting · off CPU · total 1 ms",
                "  0.9 ms  28%  SQL sqlite (Database) · total 0.9 ms",
            ]
        );

        assert!(added <= 100, "{read}");
    }

    /// A profile of only the trace's last 5 ms (`schema/waits.json`): the trace's time by share as the strip says it,
    /// the call's 28 ms from its span, the code's time before the first sample not profiled, percents that add up to
    /// 100%; what the profile covers all of it but that, its one sample said so.
    #[test]
    fn a_profile_of_part_of_a_trace_says_its_shares_of_the_trace() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../../../schema/waits.json")).unwrap();
        let doc = &cases[7]["trace"];

        let read = profile(doc, Kind::Cpu, 3).unwrap();
        let lines: Vec<&str> = read.lines().take(2).collect();

        assert_eq!(
            lines,
            [
                "CPU profile: 32 ms profiled of the trace's 35 ms · 1 sample, one every 1 ms",
                "time by share (as the time strip says it): External calls 28 ms (80%) · Not profiled 3 ms (9%) · Framework & middleware 3 ms (8%) · GC 1 ms (3%)",
            ]
        );
    }

    /// A profile that covers all of a trace of 41.6 ms: its one share said in whole ms, as the console says the trace's
    /// time (42 ms), what it covers never more than that.
    #[test]
    fn a_profile_is_never_said_longer_than_its_trace() {
        let doc = json!({"id": "N", "start": 0, "duration": 41_600, "attrs": {"telemetry.sdk.language": "nodejs"},
        "spans": [{"id": "r", "parent_id": null, "kind": "http", "name": "GET /", "start": 0, "duration": 41_600,
                   "status": "ok", "attrs": {}}],
        "profile": {
            "interval_us": 1000, "samples": 42, "dropped": 0, "bucket_us": 10000,
            "frames": [{"function": "handler", "module": null, "file": "app.ts", "line": 1, "in_app": true}],
            "stacks": [{"frames": [0], "count": 42, "at": [[0, 10], [1, 10], [2, 10], [3, 10], [4, 2]]}],
        }});

        let read = profile(&doc, Kind::Cpu, 3).unwrap();

        assert_eq!(
            read.lines().next(),
            Some("CPU profile: 42 ms profiled of the trace's 42 ms · 42 samples, one every 1 ms"),
        );
    }

    /// The same request from macOS: its CPU time an estimate, weighed from the samples taken, said so.
    #[test]
    fn a_go_profile_from_macos_says_its_cpu_time_is_an_estimate() {
        let doc = json!({"id": "G", "start": 0, "duration": 99_000, "attrs": {"telemetry.sdk.language": "go"},
        "spans": [{"id": "r", "parent_id": null, "kind": "http", "name": "GET /", "start": 0, "duration": 99_000,
                   "status": "ok", "attrs": {}}], "profile": {
            "interval_us": 1000, "samples": 30, "dropped": 0, "estimated_from": 12,
            "frames": [{"function": "editDistance", "module": "shop", "file": "similar.go", "line": 1, "in_app": true}],
            "stacks": [{"frames": [0], "count": 30}],
        }});

        let read = profile(&doc, Kind::Cpu, 3).unwrap();

        assert_eq!(
            read.lines().take(3).collect::<Vec<_>>(),
            [
                "CPU profile: ≈ 99 ms profiled of the trace's 99 ms · CPU time estimated from 12 samples (macOS hands the profiler's samples out unevenly, so each is weighed)",
                "time by share (as the time strip says it): Your code 99 ms (100%)",
                "estimated: macOS hands the profiler's samples out unevenly, so each is weighed: the times are approximate",
            ],
        );
    }

    /// The cases the console's Profile tab checks itself against (`schema/waits.json`): each row Your code reads
    /// that is no function (a wait, a call's share), by its name, with its own time in µs, most first; and the
    /// trace's time by share, as the time strip says it.
    #[test]
    fn the_shared_waits() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../../../schema/waits.json")).unwrap();

        for case in &cases {
            let profile = Profile::of(&case["trace"]).unwrap();
            let mut waits: Vec<(String, i64)> = functions(&profile.own_code())
                .into_iter()
                .filter_map(|(index, own, _)| {
                    let frame = &profile.frames[index];
                    ((frame.waiting || frame.share.is_some()) && own > 0.0)
                        .then(|| (frame.function.to_string(), own.round() as i64))
                })
                .collect();
            waits.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let mut split: Vec<(&str, i64)> = profile
                .split
                .shares
                .iter()
                .map(|share| (share.label, share.us.round() as i64))
                .collect();
            split.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));

            assert_eq!(json!(waits), case["waits"], "{}", case["name"]);
            assert_eq!(json!(split), case["shares"], "{}", case["name"]);
        }
    }

    /// get_profile over random traces (split.rs's): its head, its time by share and its waiting line are the split's
    /// (the console's) to the letter; Not profiled is a share, never a function or a path.
    #[test]
    fn get_profile_says_the_split_of_any_trace() {
        let mut next = crate::split::tests::Random::new(77);
        let mut problems = Vec::new();
        for _ in 0..300 {
            let doc = crate::split::tests::random_trace(&mut next);
            let Ok(read) = profile(&doc, Kind::Cpu, 10) else {
                continue;
            };
            let split = crate::split::split(&doc, None);
            let about = if doc["profile"].get("estimated_from").is_some() {
                "≈ "
            } else {
                ""
            };
            let head = format!(
                "CPU profile: {about}{} profiled of the trace's {} · {}",
                split.covered,
                split.time,
                split.sampled.clone().unwrap_or_default()
            );
            let shares: Vec<String> = split
                .shares
                .iter()
                .map(|share| format!("{} {} ({})", share.label, share.time, share.percent))
                .collect();
            let lines: Vec<&str> = read.lines().collect();
            if lines.first() != Some(&head.as_str()) {
                problems.push(format!("head {:?} != {head}", lines.first()));
            }
            let line = format!(
                "time by share (as the time strip says it): {}",
                shares.join(" · ")
            );
            if !shares.is_empty() && lines.get(1) != Some(&line.as_str()) {
                problems.push(format!("shares {:?} != {line}", lines.get(1)));
            }
            if let Some(waiting) = split.by_label("Waiting") {
                let said = format!(": {} ({})", waiting.time, waiting.percent);
                if !lines
                    .iter()
                    .any(|line| line.starts_with("waiting") && line.contains(&said))
                {
                    problems.push(format!("waiting {said} not in {read}"));
                }
            }
            let listed = read
                .split_once("\nfunctions by self time")
                .map_or("", |(_, rest)| rest);
            if listed.contains("Not profiled") {
                problems.push(format!("Not profiled listed as a function: {read}"));
            }
        }

        assert_eq!(problems, Vec::<String>::new());
    }

    /// An app's traces in a chain, merged: each one's calls and waits as it reads them, added up by name.
    #[test]
    fn an_apps_merged_profile_names_its_waits_as_each_trace_does() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../../../schema/waits.json")).unwrap();
        let (python, go) = (&cases[0]["trace"], &cases[3]["trace"]);

        let timed = app_profile(&[python, python], Kind::Cpu, 5).unwrap();
        let cpu = app_profile(&[go, go], Kind::Cpu, 5).unwrap();

        let list = |read: &str, head: &str| {
            read.lines()
                .skip_while(|line| !line.starts_with(head))
                .skip(1)
                .take_while(|line| !line.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let rows = |read: &str| list(read, "functions by self time");
        assert_eq!(
            rows(&timed),
            [
                "  300 ms  43%  HTTP GET analytics.example.com (External calls) · total 300 ms",
                "  120 ms  17%  SQL postgresql (Database) · total 120 ms",
                "  80 ms  11%  waiting · sleep · total 80 ms",
            ]
        );

        assert_eq!(
            rows(&cpu),
            [
                "  82 ms  42%  waiting · off CPU · total 82 ms",
                "  47 ms  24%  editDistance (yours) — similar.go:40 · total 50 ms",
                "  40 ms  20%  SQL postgresql (Database) · total 40 ms",
                "  20 ms  10%  HTTP GET prices.internal (External calls) · total 20 ms",
                "  9 ms  4%  (*App).listProducts (yours) — catalog.go:10 · total 60 ms",
            ]
        );
        // A row says the same percent of the same time in each list: of the time the profile is of.
        let row = |head: &str| {
            list(&cpu, head)
                .into_iter()
                .find(|line| line.contains("off CPU"))
        };
        assert_eq!(
            row("functions by total time"),
            Some("  82 ms  42%  waiting · off CPU · self 82 ms".to_owned())
        );
        assert_eq!(
            row("hottest paths"),
            Some("  82 ms  42%  waiting · off CPU".to_owned())
        );
    }

    /// A Taskiq task's coroutine as tracepanel-python sends it: refresh_tracking awaiting track_parcel, and again
    /// (a frame of its own, with the line it awaits at) awaiting the ORM's thread.
    #[test]
    fn a_function_awaiting_at_a_line_is_the_same_function() {
        let frame = |function: &str, file: &str, in_app: bool| json!({"function": function, "module": "shop.tasks", "file": file, "line": 26, "in_app": in_app});
        let mut awaiting = frame("refresh_tracking", "shop/tasks.py", true);
        awaiting["at_line"] = json!(32);
        let mut sleep = frame("sleep", "asyncio/tasks.py", false);
        sleep["waiting"] = json!(true);
        let doc = json!({"id": "P", "duration": 10_000, "profile": {
            "interval_us": 1000, "samples": 10,
            "frames": [awaiting, frame("refresh_tracking", "shop/tasks.py", true), frame("track_parcel", "shop/tasks.py", true), sleep],
            "stacks": [{"frames": [1, 2, 3], "count": 7}, {"frames": [0, 3], "count": 3}],
        }});
        let profile = Profile::of(&doc).unwrap();

        let rows: Vec<(&str, Option<i64>, i64)> = functions(&profile.own_code())
            .into_iter()
            .map(|(index, _, total)| {
                (
                    &*profile.frames[index].function,
                    profile.frames[index].at_line,
                    total.round() as i64,
                )
            })
            .collect();

        assert_eq!(
            rows,
            vec![
                ("sleep", None, 10_000),
                ("refresh_tracking", None, 10_000),
                ("track_parcel", None, 7_000)
            ]
        );
    }
}
