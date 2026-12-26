//! What the user asked to do with mods: one thing after another, with no questions unless
//! something is going to break.
use crate::{
    App, Jobs, State,
    failure::Failure,
    home,
    install::Job,
    later,
    plan::{Plan, Problem, Removed},
    translation, view,
};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};

pub const TASKS: &str = "tasks.json";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Deed {
    Install,
    Remove,
    /// Back as it was before it was removed.
    Restore,
    /// To the newest versions in place of those in Russian.
    English,
    /// To builds in Russian in place of those in English.
    Russian,
    /// A part of the game's translation, see translation.rs.
    PutPart,
    RemovePart,
    /// Takes away zips there by mistake, with their names for ids.
    Tidy,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Task {
    pub ids: Vec<String>,
    pub deed: Deed,
    /// The user knows what is wrong with it.
    pub sure: bool,
}

pub struct Running {
    pub task: Task,
    /// Whether there is something to download.
    pub comes: bool,
    stop: Arc<AtomicBool>,
}

/// By which one removed is told from another of the same mod.
pub fn language(in_russian: bool) -> &'static str {
    if in_russian { "ru" } else { "en" }
}

impl Task {
    pub fn plan(&self, s: &State) -> Plan {
        let ids: Vec<_> = self.ids.iter().map(String::as_str).collect();
        match self.deed {
            Deed::Install => Plan::install(&ids, &s.installed, &s.catalog),
            Deed::English => Plan::english(&ids, &s.installed, &s.catalog),
            Deed::Russian => Plan::russian(&ids, &s.installed, &s.catalog),
            Deed::Remove => Plan::remove(ids[0], &s.installed, &s.catalog),
            Deed::PutPart => {
                let version = s.about.version.as_deref();
                translation::put(ids[0], version, &s.texts, &s.catalog)
            }
            Deed::RemovePart => translation::remove(ids[0], &s.texts),
            Deed::Tidy => Plan::tidy(&ids, &s.installed),
            Deed::Restore => {
                let is_it = |r: &Removed| {
                    r.id == ids[0] && ids.get(1).is_none_or(|l| *l == language(r.in_russian))
                };
                let removed = s.removed().into_iter().find(is_it);
                removed.map_or_else(Plan::default, |r| Plan::restore(r, &s.installed, &s.catalog))
            }
        }
    }

    pub fn name<'a>(&'a self, s: &'a State) -> &'a str {
        match self.deed {
            Deed::PutPart | Deed::RemovePart => view::part_name(&self.ids[0], s.settings.ru),
            Deed::Tidy => &self.ids[0],
            Deed::Install if self.ids.len() > 1 => s.say("Обновления", "Updates"),
            Deed::English if self.ids.len() > 1 => s.say("Английские сборки", "English builds"),
            Deed::Russian if self.ids.len() > 1 => s.say("Русские сборки", "Russian builds"),
            _ => s.catalog.name_of(&self.ids[0], s.settings.ru),
        }
    }

    /// What is wrong after it, though all has gone well: our mistake, which must not go unsaid.
    fn undone(&self, s: &State) -> Option<String> {
        let (there, catalog) = (&s.installed, &s.catalog);
        let is_left = |id: &&String| {
            let m = catalog.get(id);
            match self.deed {
                Deed::Russian => m.is_some() && !there.is_in_russian(id),
                Deed::English => m.is_some_and(|m| !there.in_english(m, catalog).is_empty()),
                Deed::Install => m.is_some() && there.version(id).is_none(),
                Deed::Remove => there.version(id).is_some(),
                _ => false,
            }
        };
        let left: Vec<_> = self.ids.iter().filter(is_left).collect();
        let names: Vec<_> = left.iter().map(|id| catalog.name_of(id, s.settings.ru)).collect();
        let how = match self.deed {
            Deed::Russian => s.say("остался на английском", "stays in English"),
            Deed::English => s.say("остался на русском", "stays in Russian"),
            Deed::Install => s.say("не появился", "hasn't appeared"),
            _ => s.say("никуда не делся", "is still there"),
        };
        let ours = s.say(
            "файлы заменены, но мод {}. Это ошибка лончера, сообщите о ней.",
            "the files are changed, but the mod {}. It is a bug of the launcher, please report it.",
        );
        (!names.is_empty()).then(|| format!("{}: {}", names.join(", "), ours.replace("{}", how)))
    }

    /// To do it whatever is wrong.
    fn insist<'a>(&self, s: &'a State) -> &'a str {
        match self.deed {
            Deed::Remove => s.say("Всё равно удалить", "Remove anyway"),
            Deed::Restore => s.say("Всё равно вернуть", "Restore anyway"),
            Deed::Russian => s.say("Всё равно заменить", "Replace anyway"),
            Deed::Install if s.installed.version(&self.ids[0]).is_none() => {
                s.say("Всё равно поставить", "Install anyway")
            }
            _ => s.say("Всё равно обновить", "Update anyway"),
        }
    }
}

/// Without conflicts of what a mod brings along when it has some itself.
fn main_ones<'a>(problems: &'a [Problem], ids: &[String]) -> Vec<&'a Problem> {
    let is_main = |p: &&Problem| match p {
        Problem::Conflict { id, with, .. } => ids.contains(id) || ids.contains(with),
        _ => false,
    };
    let any = problems.iter().any(|p| is_main(&p));
    let is_aside = |p: &&Problem| matches!(p, Problem::Conflict { .. }) && !is_main(p);
    problems.iter().filter(|p| !(any && is_aside(p))).collect()
}

/// A mod needed that seems to be there already is fine, but not a second one put by it.
fn is_serious(p: &Problem, plan: &Plan, s: &State) -> bool {
    match p {
        Problem::Lookalike { id, .. } => {
            plan.put.iter().any(|p| s.catalog.mods[p.index].id == *id)
        }
        _ => true,
    }
}

/// What to tell of before the plan is carried out.
pub fn doubts(plan: &Plan, ids: &[String], s: &State) -> Vec<String> {
    let doubts = main_ones(&plan.problems, ids).into_iter().filter(|p| is_serious(p, plan, s));
    doubts.map(|p| s.problem_text(p, plan)).collect()
}

impl App {
    pub fn ask(&self, ids: Vec<String>, deed: Deed) {
        {
            let mut s = self.state.borrow_mut();
            let task = Task { ids, deed, sure: false };
            if s.data.is_none() && s.scanned {
                drop(s);
                return self.go("settings");
            }
            if !s.queue.contains(&task) && !task.ids.is_empty() {
                s.queue.push_back(task);
            }
            s.trouble.clear();
            s.failed.clear();
        }
        self.next();
    }

    /// What failed and all that waited for it.
    pub fn try_again(&self) {
        {
            let mut s = self.state.borrow_mut();
            let failed = std::mem::take(&mut s.failed);
            s.queue.extend(failed);
            s.trouble.clear();
        }
        self.next();
    }

    /// What the launcher was closed amid, or not to do it.
    pub fn go_on(&self, really: bool) {
        {
            let mut s = self.state.borrow_mut();
            let left = std::mem::take(&mut s.left);
            if really {
                s.queue.extend(left);
            }
        }
        self.next();
    }

    /// Keeps what isn't done yet for the next start.
    pub fn keep_tasks(&self) {
        let mut s = self.state.borrow_mut();
        let running = s.running.iter().map(|r| &r.task);
        let tasks = running.chain(&s.queue).chain(&s.failed).chain(&s.left);
        let tasks: Vec<_> = tasks.cloned().collect();
        if tasks != s.kept_tasks {
            let _ = home::save(&self.home.join(TASKS), &tasks);
            s.kept_tasks = tasks;
        }
    }

    /// Takes on the next task, by the game's folder as it is now.
    fn next(&self) {
        {
            let mut s = self.state.borrow_mut();
            if s.running.is_none() && s.doubted.is_none() && let Some(task) = s.queue.pop_front() {
                s.running = Some(Running { task, comes: false, stop: Arc::default() });
            } else {
                drop(s);
                return self.show();
            }
        }
        let jobs = self.ui();
        let jobs = jobs.global::<Jobs>();
        jobs.set_progress(0.);
        jobs.set_text("".into());
        self.scan(|app| {
            let doubted = {
                let mut s = app.state.borrow_mut();
                let Some(running) = &s.running else { return };
                let (task, plan) = (running.task.clone(), running.task.plan(&s));
                let doubts = doubts(&plan, &task.ids, &s);
                let doubted = !doubts.is_empty() && !task.sure && s.data.is_some();
                if doubted {
                    let ui = app.ui();
                    ui.set_doubt_title(task.name(&s).into());
                    ui.set_doubt_go(task.insist(&s).into());
                    ui.set_doubts(view::model(doubts.iter().map(|d| d.as_str().into())));
                    s.running = None;
                    s.doubted = Some(task);
                }
                doubted.then_some(()).ok_or(plan)
            };
            match doubted {
                Ok(()) => {
                    app.show();
                    app.ui().invoke_take_keys();
                }
                Err(plan) => app.carry_out(plan),
            }
        });
    }

    fn carry_out(&self, plan: Plan) {
        let (job, data, source, total, stop) = {
            let s = self.state.borrow();
            let (Some(running), Some(data)) = (&s.running, &s.data) else {
                drop(s);
                return self.finish(Err(Failure::Cancelled));
            };
            let files = plan.put.iter().map(|p| p.release.file.clone());
            let put: Vec<_> = files.chain(plan.files).collect();
            let total = put.iter().map(|f| f.size).sum::<u64>();
            let take = plan.take.iter().map(|t| t.zip.clone()).collect();
            let back = plan.back.map_or(vec![], |r| r.zips);
            (Job { put, take, back }, data.clone(), s.source.clone(), total, running.stop.clone())
        };
        if total > 0 {
            self.show_progress(0, total);
            if let Some(running) = &mut self.state.borrow_mut().running {
                running.comes = true;
            }
            self.show();
        }
        let (home, swapping) = (self.home.clone(), self.swapping.clone());
        thread::spawn(move || {
            let (got, told) = (Cell::new(0), Cell::new(None::<Instant>));
            let go_on = |n| {
                got.set(got.get() + n);
                if told.get().is_none_or(|t| t.elapsed() > Duration::from_millis(100)) {
                    told.set(Some(Instant::now()));
                    let got = got.get();
                    later(move |app| app.show_progress(got, total));
                }
                !stop.load(Relaxed)
            };
            let result = job.run(&data, &home, &source, &go_on, &|| swapping.store(true, Relaxed));
            swapping.store(false, Relaxed);
            later(move |app| app.finish(result));
        });
    }

    fn show_progress(&self, got: u64, total: u64) {
        let s = self.state.borrow();
        let ui = self.ui();
        let jobs = ui.global::<Jobs>();
        jobs.set_text(s.come_text(got, total).into());
        jobs.set_progress(got as f32 / total.max(1) as f32);
    }

    fn finish(&self, result: Result<(), Failure>) {
        let mut done = None;
        {
            let mut s = self.state.borrow_mut();
            let Some(Running { task, .. }) = s.running.take() else { return };
            if result.is_ok() {
                s.just_put.extend(task.ids.iter().cloned());
                done = Some(task.clone());
            }
            if let Err(why) = result && why != Failure::Cancelled {
                s.trouble = format!("{}: {}", task.name(&s), why.text(s.settings.ru));
                // The next ones would most likely stumble on the same.
                s.failed = [task].into_iter().chain(std::mem::take(&mut s.queue)).collect();
            }
        }
        self.scan(move |app| {
            let undone = done.and_then(|t| t.undone(&app.state.borrow()));
            if let Some(why) = undone {
                let mut s = app.state.borrow_mut();
                s.trouble = why;
                s.failed.clear();
            }
            app.next();
        });
    }

    /// The download that runs, or a task that waits.
    pub fn cancel(&self, id: &str) {
        {
            let mut s = self.state.borrow_mut();
            match &s.running {
                Some(r) if r.task.ids.iter().any(|i| i == id) => r.stop.store(true, Relaxed),
                _ => s.queue.retain(|t| t.ids.iter().all(|i| i != id)),
            }
        }
        self.show();
    }

    pub fn answer_doubt(&self, go_on: bool) {
        {
            let mut s = self.state.borrow_mut();
            if let Some(task) = s.doubted.take().filter(|_| go_on) {
                s.queue.push_front(Task { sure: true, ..task });
            }
        }
        let ui = self.ui();
        ui.set_doubts(Default::default());
        ui.invoke_take_keys();
        self.next();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflicts_of_what_comes_along_are_left_out() {
        let conflict = |id: &str, with: &str| {
            let (id, with, spec) = (id.into(), with.into(), String::new());
            Problem::Conflict { id, with, spec, why: None }
        };
        let broken = Problem::Broken { id: "lib".into(), why: "why".into() };
        let all = [conflict("big", "rival"), conflict("big", "lib"), broken];
        assert_eq!(main_ones(&all, &["rival".into()]), [&all[0], &all[2]]);
        assert_eq!(main_ones(&all, &["other".into()]), [&all[0], &all[1], &all[2]]);
    }
}
