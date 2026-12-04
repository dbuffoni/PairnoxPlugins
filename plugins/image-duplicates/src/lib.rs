//! Image duplicates: finds pictures that are copies of each other, resized or
//! saved again (a perceptual "difference hash", see `hash`).
//!
//! Commands: `find` (and `find-strict`, `find-loose`), `move-extras`,
//! `move-marked`, and the panel columns `column:similar` and `column:picture`.
//! The list is shown with `show_results` when the context allows it.
//!
//! The plugin reads each picture (`read_bytes`) and decodes and hashes it
//! itself: the app has no picture code for this. Formats: JPEG, PNG, GIF,
//! WebP, BMP, TIFF and ICO. HEIC and camera RAW files are not read.

mod hash;
mod host;
#[cfg(test)]
mod testing;

use hash::{FILE_LIMIT, distance, likeness};
use pnxr_sdk::fs::{self, Entry};
use pnxr_sdk::{Error, Request, Result, basename, join, json, print};

pnxr_sdk::entry!(run);

const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "ico",
];
/// Hashes that differ in at most this many of 64 bits count as similar.
const DEFAULT_DISTANCE: u32 = 6;
const EXTRAS_FOLDER: &str = "_similar-extras";

#[derive(Debug, Clone)]
pub struct Picture {
    pub path: String,
    pub hash: u64,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub modified: Option<i64>,
}

impl Picture {
    fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

pub fn is_picture(name: &str) -> bool {
    match name.rfind('.') {
        Some(dot) if dot > 0 => EXTENSIONS.contains(&name[dot + 1..].to_ascii_lowercase().as_str()),
        _ => false,
    }
}

pub fn human(bytes: u64) -> String {
    let units = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", units[unit])
    }
}

/// Groups of similar pictures; in each, the best copy (most pixels, then the
/// larger file, then the name) first. Groups are ordered by size.
pub fn group(pictures: &[Picture], max_distance: u32) -> Vec<Vec<Picture>> {
    let mut parent: Vec<usize> = (0..pictures.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for i in 0..pictures.len() {
        for j in i + 1..pictures.len() {
            if distance(pictures[i].hash, pictures[j].hash) <= max_distance {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut groups: Vec<(usize, Vec<Picture>)> = Vec::new();
    for (i, picture) in pictures.iter().enumerate() {
        let key = root(&mut parent, i);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, members)) => members.push(picture.clone()),
            None => groups.push((key, vec![picture.clone()])),
        }
    }
    let mut result: Vec<Vec<Picture>> = groups
        .into_iter()
        .map(|(_, g)| g)
        .filter(|g| g.len() > 1)
        .collect();
    for g in &mut result {
        g.sort_by(|a, b| {
            b.pixels()
                .cmp(&a.pixels())
                .then(b.bytes.cmp(&a.bytes))
                .then(a.path.cmp(&b.path))
        });
    }
    result.sort_by(|a, b| b.len().cmp(&a.len()).then(a[0].path.cmp(&b[0].path)));
    result
}

fn hash_all(paths: &[String], dates: &[(String, Option<i64>)]) -> Result<Vec<Picture>> {
    let mut pictures = Vec::new();
    for path in paths {
        // A file that cannot be read (a folder in a selection, too big, no
        // permission) is not a picture for this plugin: it is left out.
        let Ok(data) = host::read_bytes(path) else {
            continue;
        };
        if data.len() as u64 > FILE_LIMIT {
            continue;
        }
        if let Some(info) = hash::describe(&data) {
            pictures.push(Picture {
                path: path.clone(),
                hash: info.hash,
                width: info.width,
                height: info.height,
                bytes: info.bytes,
                modified: dates.iter().find(|(p, _)| p == path).and_then(|(_, m)| *m),
            });
        }
    }
    Ok(pictures)
}

fn collect(roots: &[String], dates: &mut Vec<(String, Option<i64>)>) -> Result<Vec<String>> {
    fn visit(
        path: &str,
        depth: u32,
        found: &mut Vec<String>,
        dates: &mut Vec<(String, Option<i64>)>,
    ) -> Result<()> {
        let entry: Entry = fs::stat(path)?;
        if entry.is_file() {
            if is_picture(&entry.name) {
                found.push(entry.path.clone());
                dates.push((entry.path, entry.modified));
            }
        } else if entry.is_dir() && depth < 32 {
            for child in fs::list(path)? {
                if child.name == EXTRAS_FOLDER {
                    continue;
                }
                visit(&child.path, depth + 1, found, dates)?;
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    for root in roots {
        visit(root, 0, &mut found, dates)?;
    }
    Ok(found)
}

/// A date as `YYYY-MM-DD` from milliseconds since 1970 (UTC).
pub fn day(millis: Option<i64>) -> String {
    let Some(millis) = millis else {
        return String::new();
    };
    let days = millis.div_euclid(86_400_000);
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn shown(path: &str, panel: &Option<String>) -> String {
    match panel {
        Some(base) => {
            let prefix = if base.ends_with('/') {
                base.clone()
            } else {
                format!("{base}/")
            };
            path.strip_prefix(&prefix).unwrap_or(path).to_owned()
        }
        None => path.to_owned(),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        one.to_owned()
    } else {
        many.to_owned()
    }
}

fn move_aside(paths: &[String], panel: &Option<String>, what: (&str, &str)) -> Result<()> {
    let panel = panel
        .as_deref()
        .ok_or_else(|| Error::new("InvalidArgument", "run this from a panel"))?;
    let folder = join(&[panel, EXTRAS_FOLDER]);
    if !fs::exists(&folder)? {
        fs::mkdir(&folder)?;
    }
    let mut moved = 0;
    for path in paths {
        let name = basename(path);
        let mut target = join(&[&folder, name]);
        let mut n = 2;
        while fs::exists(&target)? {
            let (stem, ext) = match name.rfind('.') {
                Some(dot) => (&name[..dot], &name[dot..]),
                None => (name, ""),
            };
            target = join(&[&folder, &format!("{stem} ({n}){ext}")]);
            n += 1;
        }
        fs::rename(path, &target)?;
        print(&format!(
            "{} -> {}",
            shown(path, &Some(panel.to_owned())),
            shown(&target, &Some(panel.to_owned()))
        ));
        moved += 1;
    }
    let word = if moved == 1 { what.0 } else { what.1 };
    print(&format!("moved {moved} {word} to {EXTRAS_FOLDER}"));
    Ok(())
}

fn show_list(groups: &[Vec<Picture>], total: usize, panel: &Option<String>) -> Result<()> {
    let mut rows = Vec::new();
    for (index, g) in groups.iter().enumerate() {
        for (position, p) in g.iter().enumerate() {
            let like = if position == 0 {
                100
            } else {
                likeness(p.hash, g[0].hash)
            };
            rows.push(json!({
                "path": p.path,
                "cells": [
                    format!("#{}", index + 1),
                    if position == 0 { "best".to_owned() } else { format!("{like}%") },
                    format!("{}x{}", p.width, p.height),
                    human(p.bytes),
                    day(p.modified),
                    shown(&p.path, panel),
                ],
                "values": [index + 1, if position == 0 { 101 } else { like }, p.pixels(), p.bytes, p.modified.unwrap_or(0)],
                "keep": position == 0,
            }));
        }
    }
    fs::show_results(&json!({
        "title": format!("Similar pictures: {} {} among {total}", groups.len(), plural(groups.len(), "group", "groups")),
        "columns": ["Group", "Match", "Pixels", "Size", "Date", "File"],
        "rows": rows,
        "actions": [{ "key": "m", "title": "move aside", "command": "move-marked" }],
    }))
}

/// Runs the command of `request`.
pub fn run(request: Request) -> Result<()> {
    let ctx = request.context();
    let mut command = ctx.command.clone();
    if command.is_empty() {
        command = request.id.clone();
    }
    let mut max_distance = DEFAULT_DISTANCE;
    for (name, bits) in [("strict", 2), ("loose", 10)] {
        if let Some(base) = command.strip_suffix(&format!("-{name}")) {
            command = base.to_owned();
            max_distance = bits;
        }
    }
    let panel = ctx.panel.clone();
    match command.as_str() {
        "column:similar" => {
            let pictures = hash_all(&ctx.selection, &[])?;
            let groups = group(&pictures, max_distance);
            for path in &ctx.selection {
                let mut line = String::new();
                for (index, g) in groups.iter().enumerate() {
                    if let Some(position) = g.iter().position(|p| &p.path == path) {
                        line = if position == 0 {
                            format!("#{} best", index + 1)
                        } else {
                            format!("#{} {}%", index + 1, likeness(g[position].hash, g[0].hash))
                        };
                    }
                }
                print(&line);
            }
        }
        "column:picture" => {
            let pictures = hash_all(&ctx.selection, &[])?;
            for path in &ctx.selection {
                match pictures.iter().find(|p| &p.path == path) {
                    Some(p) => print(&format!("{}x{}", p.width, p.height)),
                    None => print(""),
                }
            }
        }
        "move-marked" => {
            if ctx.selection.is_empty() {
                return Err(Error::new("InvalidArgument", "nothing is marked"));
            }
            move_aside(
                &ctx.selection,
                &panel,
                ("marked picture", "marked pictures"),
            )?;
        }
        "find" | "move-extras" => {
            let roots: Vec<String> = if !ctx.selection.is_empty() {
                ctx.selection.clone()
            } else if let Some(p) = &panel {
                vec![p.clone()]
            } else {
                return Err(Error::new("InvalidArgument", "no folder to look in"));
            };
            let mut dates = Vec::new();
            let paths = collect(&roots, &mut dates)?;
            let pictures = hash_all(&paths, &dates)?;
            let groups = group(&pictures, max_distance);
            if groups.is_empty() {
                print(&format!(
                    "No similar pictures among {} pictures",
                    pictures.len()
                ));
            } else if command == "find" && ctx.results {
                show_list(&groups, pictures.len(), &panel)?;
            } else if command == "find" {
                let extras: usize = groups.iter().map(|g| g.len() - 1).sum();
                print(&format!(
                    "{} {} of similar pictures among {} ({extras} extra copies)",
                    groups.len(),
                    plural(groups.len(), "group", "groups"),
                    pictures.len()
                ));
                for (index, g) in groups.iter().enumerate() {
                    print("");
                    print(&format!(
                        "Group {}: {} pictures. Keep the first.",
                        index + 1,
                        g.len()
                    ));
                    for (position, p) in g.iter().enumerate() {
                        let same = position > 0
                            && p.hash == g[0].hash
                            && p.width == g[0].width
                            && p.height == g[0].height;
                        let note = if position == 0 {
                            "keep".to_owned()
                        } else {
                            format!(
                                "{}%{}",
                                likeness(p.hash, g[0].hash),
                                if same { ", same picture" } else { "" }
                            )
                        };
                        print(&format!(
                            "  {note:<20} {}x{}, {}  {}",
                            p.width,
                            p.height,
                            human(p.bytes),
                            shown(&p.path, &panel)
                        ));
                    }
                }
            } else {
                let extras: Vec<String> = groups
                    .iter()
                    .flat_map(|g| g[1..].iter().map(|p| p.path.clone()))
                    .collect();
                move_aside(&extras, &panel, ("extra copy", "extra copies"))?;
            }
        }
        other => {
            return Err(Error::new(
                "InvalidArgument",
                format!("unknown command {other}"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Mock;

    fn pic(path: &str, hash: u64, w: u32) -> Picture {
        Picture {
            path: path.into(),
            hash,
            width: w,
            height: w,
            bytes: 10,
            modified: None,
        }
    }

    #[test]
    fn groups_similar_and_keeps_the_largest_first() {
        let pictures = vec![pic("a", 0, 10), pic("b", 0b11, 20), pic("c", u64::MAX, 5)];
        let groups = group(&pictures, 6);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0][0].path, "b");
        assert_eq!(groups[0][1].path, "a");
    }

    #[test]
    fn dates_and_sizes() {
        assert_eq!(day(Some(0)), "1970-01-01");
        assert_eq!(day(Some(1_700_000_000_000)), "2023-11-14");
        assert_eq!(human(2048), "2.0 KiB");
        assert!(
            is_picture("A.JPG")
                && !is_picture("a.txt")
                && !is_picture(".jpg")
                && !is_picture("a.heic")
        );
    }

    fn request(command: &str, selection: &[&str], results: bool) -> Request {
        let ctx = pnxr_sdk::Context {
            command: command.into(),
            panel: Some("/p".into()),
            other: None,
            selection: selection.iter().map(|s| (*s).to_owned()).collect(),
            results,
        };
        Request::command(command, ctx)
    }

    #[test]
    fn find_prints_the_groups() {
        let mock = Mock::with_pictures();
        run(request("find", &[], false)).unwrap();
        let out = mock.output().join("\n");
        assert!(out.contains("1 group of similar pictures among 3"), "{out}");
        assert!(
            out.contains("big.png") && out.contains("small.png"),
            "{out}"
        );
        assert!(!out.contains("other.png"), "{out}");
    }

    #[test]
    fn find_shows_a_list_when_it_can() {
        let mock = Mock::with_pictures();
        run(request("find", &[], true)).unwrap();
        let shown = mock.results().expect("a list of results");
        assert_eq!(shown["rows"].as_array().unwrap().len(), 2);
        assert_eq!(shown["rows"][0]["path"], "/p/big.png");
    }

    #[test]
    fn strict_and_loose_change_the_match() {
        let mock = Mock::with_pictures();
        run(request("find-strict", &[], false)).unwrap();
        run(request("find-loose", &[], false)).unwrap();
        assert!(mock.output().iter().any(|l| l.contains("group")));
    }

    #[test]
    fn move_extras_moves_the_smaller_copy_aside() {
        let mock = Mock::with_pictures();
        run(request("move-extras", &[], false)).unwrap();
        assert!(mock.exists("/p/big.png"));
        assert!(mock.exists("/p/other.png"));
        assert!(!mock.exists("/p/small.png"));
        assert!(mock.exists("/p/_similar-extras/small.png"));
    }

    #[test]
    fn move_marked_moves_the_selection() {
        let mock = Mock::with_pictures();
        run(request("move-marked", &["/p/other.png"], false)).unwrap();
        assert!(mock.exists("/p/_similar-extras/other.png"));
        assert!(run(request("move-marked", &[], false)).is_err());
    }

    #[test]
    fn columns_print_one_line_per_file() {
        let mock = Mock::with_pictures();
        let sel = ["/p/big.png", "/p/small.png", "/p/other.png", "/p/notes.txt"];
        run(request("column:similar", &sel, false)).unwrap();
        let lines = mock.output();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], "#1 best");
        assert!(lines[1].starts_with("#1 ") && lines[1].ends_with('%'));
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "");
        mock.clear_output();
        run(request("column:picture", &sel, false)).unwrap();
        assert_eq!(mock.output(), ["400x300", "100x75", "400x300", ""]);
    }

    #[test]
    fn unknown_commands_fail() {
        let _mock = Mock::with_pictures();
        assert!(run(request("nope", &[], false)).is_err());
    }
}
