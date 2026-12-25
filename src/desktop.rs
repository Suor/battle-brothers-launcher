//! The desktop's menu entry: only by it Wayland's taskbar knows the program's icon.
use crate::{home, skin, update};
use std::fs;

const ID: &str = "bbm-launcher";

pub fn tell() {
    let _ = slint::set_xdg_app_id(ID);
    // Next to the program's own dir
    let path = home::default_dir().with_file_name("applications").join(format!("{ID}.desktop"));
    let icon = home::default_dir().with_file_name("icons").join(format!("{ID}.png"));
    if fs::read(&icon).ok().as_deref() != Some(skin::ICON) {
        let _ = home::write(&icon, skin::ICON);
    }
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Battle Brothers Mods\nExec=\"{}\"\nIcon={}\n\
         Categories=Game;\nStartupWMClass={ID}\n",
        update::exe().display(),
        icon.display()
    );
    if fs::read_to_string(&path).ok().as_ref() != Some(&entry) {
        let _ = home::write(&path, entry.as_bytes());
    }
}
