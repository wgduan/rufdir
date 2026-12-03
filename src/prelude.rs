//! Imports shared by the whole project (avoid repeating a long list of `use` in every module).
//!
//! Module headers usually need only two lines:
//!
//! ```ignore
//! use crate::prelude::*;
//! use crate::*;
//! ```

pub(crate) use eframe::egui;
pub(crate) use egui::{
    FontData, FontDefinitions, FontFamily, Layout, ProgressBar, ScrollArea, TextEdit, Vec2,
};
pub(crate) use std::collections::{BTreeSet, HashMap, HashSet};
pub(crate) use std::fs;
pub(crate) use std::io::{self, Read, Seek, SeekFrom};
pub(crate) use std::path::{Path, PathBuf};
pub(crate) use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
pub(crate) use std::sync::mpsc::{self, Receiver, Sender};
pub(crate) use std::sync::{Arc, Mutex, OnceLock};
pub(crate) use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
