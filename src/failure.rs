//! What can go wrong, in words for the user.
use std::io;

#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    NoConnection,
    /// The server answers, but not with the file.
    Status(u16),
    /// The catalog isn't one.
    BadCatalog(String),
    /// What came isn't the file the catalog promises.
    BadFile(String),
    Cancelled,
    GameRuns,
    /// A file we know nothing of has the name we need.
    Taken(String),
    Disk(String),
    /// A failed change could not be undone; where the files taken away are.
    HalfDone(String),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Self::Disk(e.to_string())
    }
}

impl Failure {
    pub fn text(&self, ru: bool) -> String {
        let (r, e) = match self {
            Self::NoConnection => ("Нет связи с сервером".into(), "No connection".into()),
            Self::Status(code) => {
                let ru = format!("На сервере неполадка (ошибка {code})");
                (ru, format!("Server trouble ({code})"))
            }
            Self::BadCatalog(why) => {
                (format!("Каталог не читается: {why}"), format!("Unreadable catalog: {why}"))
            }
            Self::BadFile(name) => (
                format!("Файл {name} пришёл не тот, что обещан в каталоге. Попробуйте ещё раз."),
                format!("{name} isn't the file the catalog promises. Try again."),
            ),
            Self::Cancelled => ("Отменено".into(), "Cancelled".into()),
            Self::GameRuns => (
                "Игра запущена. Закройте её: пока она работает, моды менять нельзя.".into(),
                "The game is running. Close it: mods can't be changed under it.".into(),
            ),
            Self::Taken(name) => (
                format!("В папке игры уже есть неизвестный файл {name}. Уберите его сами."),
                format!("The game's folder has an unknown file {name}. Move it away yourself."),
            ),
            Self::Disk(why) => (format!("Ошибка диска: {why}"), format!("Disk error: {why}")),
            Self::HalfDone(dir) => (
                format!("Не получилось ни закончить, ни вернуть всё назад. Прежние файлы: {dir}"),
                format!("Failed both to finish and to undo. The files from before: {dir}"),
            ),
        };
        if ru { r } else { e }
    }
}
