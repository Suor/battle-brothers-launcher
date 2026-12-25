//! Pictures scaled to the very pixels they take: the software renderer has no smoothing of its own.
use crate::source::Source;
use image::{DynamicImage, imageops::FilterType};
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Condvar, Mutex},
    thread,
};

/// The file, the width and the height; no size: only to have the file.
type Key = (String, u32, u32);
/// Without transparency, which the catalog's pictures lack: these are only copied to the screen.
type Pixels = SharedPixelBuffer<Rgb8Pixel>;

/// About 150 MB: the thumbnails of all the cards in a large window, and a few whole pictures.
const KEPT_PIXELS: u32 = 50 << 20;

/// What the workers are to make.
#[derive(Default)]
struct Tasks {
    /// On the screen now.
    wanted: VecDeque<Key>,
    /// Those that may be shown next, for them not to appear late.
    ahead: VecDeque<Key>,
}

pub struct Pictures {
    source: Arc<Mutex<Arc<Source>>>,
    /// The last one shown large: decoding it takes longer than scaling.
    large: RefCell<Option<(String, DynamicImage)>>,
    ready: RefCell<HashMap<Key, Image>>,
    /// Of those ready, the oldest first.
    order: RefCell<VecDeque<Key>>,
    asked: RefCell<HashSet<Key>>,
    tasks: Arc<(Mutex<Tasks>, Condvar)>,
    /// Of the cards' thumbnails.
    size: Cell<(u32, u32)>,
}

/// The next one to make and whether it is on the screen.
fn next((tasks, news): &(Mutex<Tasks>, Condvar)) -> (Key, bool) {
    let mut tasks = tasks.lock().unwrap();
    loop {
        if let Some(key) = tasks.wanted.pop_front() {
            tasks.ahead.retain(|k| *k != key);
            return (key, true);
        }
        if let Some(key) = tasks.ahead.pop_front() {
            return (key, false);
        }
        tasks = news.wait(tasks).unwrap();
    }
}

fn pixels(i: DynamicImage) -> Pixels {
    let i = i.into_rgb8();
    SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height())
}

impl Pictures {
    /// `done` is called in worker threads with each thumbnail made, for `add`.
    pub fn new(
        source: Arc<Source>,
        done: impl Fn(Key, Option<Pixels>) + Clone + Send + 'static,
    ) -> Self {
        let source = Arc::new(Mutex::new(source));
        let tasks: Arc<(Mutex<Tasks>, Condvar)> = Arc::default();
        for _ in 0..thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2).min(4)) {
            let (source, tasks, done) = (source.clone(), tasks.clone(), done.clone());
            thread::spawn(move || loop {
                let (key, is_wanted) = next(&tasks);
                let from = source.lock().unwrap().clone();
                let path = from.picture_path(&key.0);
                let path = if is_wanted || path.exists() { from.picture(&key.0) } else { continue };
                let Ok(path) = path else { continue };
                if key.1 == 0 {
                    done(key, None);
                } else if let Ok(i) = image::open(path) {
                    let i = i.resize_to_fill(key.1, key.2, FilterType::CatmullRom);
                    done(key, Some(pixels(i)));
                }
            });
        }
        let (large, ready, order, asked, size) = Default::default();
        Self { source, large, ready, order, asked, tasks, size }
    }

    /// Those that failed will be asked for again.
    pub fn renew(&self, source: Arc<Source>) {
        *self.source.lock().unwrap() = source;
        self.asked.borrow_mut().clear();
    }

    /// Whether it is waited for.
    pub fn add(&self, key: Key, pixels: Option<Pixels>) -> bool {
        let is_waited = self.asked.borrow_mut().remove(&key);
        if let Some(pixels) = pixels {
            self.keep(key, Image::from_rgb8(pixels));
        }
        is_waited
    }

    /// Makes the cards' thumbnails of these before they are shown; the size stays when None.
    pub fn prepare<'a>(&self, names: impl Iterator<Item = &'a str>, size: Option<(u32, u32)>) {
        let (w, h) = size.unwrap_or(self.size.get());
        self.size.set((w, h));
        let (ready, (tasks, news)) = (self.ready.borrow(), &*self.tasks);
        let keys = names.map(|n| (n.to_string(), w, h)).filter(|k| !ready.contains_key(k));
        tasks.lock().unwrap().ahead = keys.filter(|_| w > 0 && h > 0).collect();
        news.notify_all();
    }

    fn keep(&self, key: Key, image: Image) {
        let (mut ready, mut order) = (self.ready.borrow_mut(), self.order.borrow_mut());
        while order.iter().map(|(_, w, h)| w * h).sum::<u32>() > KEPT_PIXELS {
            ready.remove(&order.pop_front().unwrap());
        }
        if ready.insert(key.clone(), image).is_none() {
            order.push_back(key);
        }
    }

    fn ask(&self, key: Key) {
        if self.asked.borrow_mut().insert(key.clone()) {
            let (tasks, news) = &*self.tasks;
            tasks.lock().unwrap().wanted.push_back(key);
            news.notify_one();
        }
    }

    /// The picture filling w×h pixels, what sticks out is cropped; empty until it is made.
    pub fn thumbnail(&self, name: &str, w: u32, h: u32) -> Image {
        let key = (name.to_string(), w, h);
        if let Some(i) = self.ready.borrow().get(&key) {
            return i.clone();
        }
        if w > 0 && h > 0 {
            self.ask(key);
        }
        Image::default()
    }

    /// The whole picture in w×h pixels, which are of its shape; empty until it is downloaded.
    pub fn whole(&self, name: &str, w: u32, h: u32) -> Image {
        let mut large = self.large.borrow_mut();
        if large.as_ref().is_none_or(|(n, _)| n != name) {
            let path = self.source.lock().unwrap().picture_path(name);
            if !path.exists() {
                self.ask((name.to_string(), 0, 0));
                return Image::default();
            }
            *large = image::open(path).ok().map(|i| (name.to_string(), i));
        }
        let Some((_, full)) = &*large else { return Image::default() };
        // The renderer enlarges by itself: a zoomed picture would take too much memory.
        let key = (name.to_string(), w.clamp(1, full.width()), h.clamp(1, full.height()));
        if let Some(i) = self.ready.borrow().get(&key) {
            return i.clone();
        }
        let i = Image::from_rgb8(pixels(full.resize_exact(key.1, key.2, FilterType::CatmullRom)));
        self.keep(key, i.clone());
        i
    }
}
