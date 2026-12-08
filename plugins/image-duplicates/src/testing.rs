//! A fake host for the native tests: a small file system and a record of
//! what the plugin printed and showed.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::rc::Rc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::imageops::FilterType;
use image::{DynamicImage, ImageBuffer, ImageFormat, Rgb};
use pnxr_sdk::{Error, Result, Value, json};

type Backend = Rc<dyn Fn(&str, &Value) -> Result<Value>>;

thread_local! {
    static BACKEND: RefCell<Option<Backend>> = const { RefCell::new(None) };
}

pub fn with_backend<T>(f: impl FnOnce(&dyn Fn(&str, &Value) -> Result<Value>) -> T) -> T {
    let backend = BACKEND
        .with(|b| b.borrow().clone())
        .expect("no mock host set");
    f(&*backend)
}

/// A picture with a diagonal gradient and a bright blob at `(cx, cy)`.
pub fn scene(width: u32, height: u32, cx: f32, cy: f32) -> DynamicImage {
    DynamicImage::ImageRgb8(ImageBuffer::from_fn(width, height, |x, y| {
        let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
        let blob = (-(((u - cx).powi(2) + (v - cy).powi(2)) * 40.0)).exp();
        let value = (u * 120.0 + v * 60.0 + blob * 120.0).min(255.0) as u8;
        Rgb([value, value / 2, 255 - value])
    }))
}

pub fn encode(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

#[derive(Default)]
struct State {
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    printed: Vec<String>,
    results: Option<Value>,
    /// The last dialog asked, and the answer to give (`Some(None)`: cancel).
    form: Option<Value>,
    form_answer: Option<Option<Value>>,
    confirm: bool,
    progress: usize,
    trashed: Vec<String>,
    store: BTreeMap<String, Value>,
}

/// The fake host. Dropping it removes it.
pub struct Mock(Rc<RefCell<State>>);

fn parent(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(p, _)| p.to_owned())
        .unwrap_or_default()
}

fn entry(state: &State, path: &str) -> Result<Value> {
    let name = path.rsplit('/').next().unwrap_or("");
    if let Some(data) = state.files.get(path) {
        Ok(
            json!({ "name": name, "path": path, "kind": "file", "size": data.len(), "modified": 1_700_000_000_000i64 }),
        )
    } else if state.dirs.contains(path) {
        Ok(json!({ "name": name, "path": path, "kind": "dir", "size": 0, "modified": null }))
    } else {
        Err(Error::new("NotFound", path))
    }
}

impl Mock {
    /// `/p` with `big.png`, a smaller copy of it, another picture and a text file.
    pub fn with_pictures() -> Mock {
        let big = scene(400, 300, 0.3, 0.3);
        let small = big.resize_exact(100, 75, FilterType::Lanczos3);
        let other = scene(400, 300, 0.8, 0.7);
        let mut state = State::default();
        state.dirs.insert("/p".into());
        state
            .files
            .insert("/p/big.png".into(), encode(&big, ImageFormat::Png));
        state
            .files
            .insert("/p/small.png".into(), encode(&small, ImageFormat::Png));
        state
            .files
            .insert("/p/other.png".into(), encode(&other, ImageFormat::Png));
        state.files.insert("/p/notes.txt".into(), b"hello".to_vec());
        Mock::install(state)
    }

    fn install(state: State) -> Mock {
        let state = Rc::new(RefCell::new(state));
        let shared = state.clone();
        let backend: Backend = Rc::new(move |op, args| {
            let mut s = shared.borrow_mut();
            let arg = |i: usize| args[i].as_str().unwrap_or_default().to_owned();
            match op {
                "print" => {
                    s.printed.push(arg(0));
                    Ok(Value::Null)
                }
                "show_results" => {
                    s.results = Some(args[0].clone());
                    Ok(Value::Null)
                }
                "progress" => {
                    s.progress += 1;
                    Ok(Value::Null)
                }
                "status" => Ok(Value::Null),
                "form" => {
                    s.form = Some(args[0].clone());
                    match s.form_answer.clone() {
                        Some(Some(answer)) => Ok(answer),
                        Some(None) => Ok(Value::Null),
                        // No answer given: what the form offered.
                        None => {
                            let mut answer = serde_json::Map::new();
                            for f in args[0]["fields"].as_array().into_iter().flatten() {
                                if let Some(name) = f["name"].as_str() {
                                    answer.insert(name.to_owned(), f["value"].clone());
                                }
                            }
                            Ok(Value::Object(answer))
                        }
                    }
                }
                "confirm" => Ok(json!(s.confirm)),
                "delete" => {
                    let paths: Vec<String> = args[0]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|p| p.as_str().map(str::to_owned))
                        .collect();
                    for path in paths {
                        s.files.remove(&path);
                        s.trashed.push(path);
                    }
                    Ok(Value::Null)
                }
                "store_get" => Ok(s.store.get(&arg(0)).cloned().unwrap_or(Value::Null)),
                "store_set" => {
                    let value = args[1].clone();
                    s.store.insert(arg(0), value);
                    Ok(Value::Null)
                }
                "stat" => entry(&s, &arg(0)),
                "exists" => Ok(json!(
                    s.files.contains_key(&arg(0)) || s.dirs.contains(&arg(0))
                )),
                "list" => {
                    let dir = arg(0);
                    let mut rows = Vec::new();
                    for path in s.files.keys().chain(s.dirs.iter()) {
                        if parent(path) == dir && *path != dir {
                            rows.push(entry(&s, path)?);
                        }
                    }
                    Ok(Value::Array(rows))
                }
                "mkdir" => {
                    s.dirs.insert(arg(0));
                    Ok(Value::Null)
                }
                "rename" => {
                    let (from, to) = (arg(0), arg(1));
                    let data = s
                        .files
                        .remove(&from)
                        .ok_or_else(|| Error::new("NotFound", from))?;
                    s.files.insert(to, data);
                    Ok(Value::Null)
                }
                "read_bytes" => match s.files.get(&arg(0)) {
                    Some(data) => Ok(json!(STANDARD.encode(data))),
                    None => Err(Error::new("NotFound", arg(0))),
                },
                other => Err(Error::new("Unsupported", other)),
            }
        });
        let for_sdk = backend.clone();
        pnxr_sdk::set_backend(move |op, args| for_sdk(op, args));
        BACKEND.with(|b| *b.borrow_mut() = Some(backend));
        Mock(state)
    }

    pub fn output(&self) -> Vec<String> {
        self.0.borrow().printed.clone()
    }

    pub fn clear_output(&self) {
        self.0.borrow_mut().printed.clear();
    }

    pub fn results(&self) -> Option<Value> {
        self.0.borrow().results.clone()
    }

    /// The last dialog the plugin asked.
    pub fn form(&self) -> Option<Value> {
        self.0.borrow().form.clone()
    }

    /// What the next dialogs answer (`None`: the user cancels).
    pub fn answer_form(&self, answer: Option<Value>) {
        self.0.borrow_mut().form_answer = Some(answer);
    }

    /// The answer to yes or no questions.
    pub fn answer_confirm(&self, yes: bool) {
        self.0.borrow_mut().confirm = yes;
    }

    /// How many times the progress bar was moved.
    pub fn progress(&self) -> usize {
        self.0.borrow().progress
    }

    /// What was deleted to the trash.
    pub fn trashed(&self) -> Vec<String> {
        self.0.borrow().trashed.clone()
    }

    pub fn exists(&self, path: &str) -> bool {
        self.0.borrow().files.contains_key(path)
    }
}
