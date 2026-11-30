//! The File menu of the Swift app (`configureMenu` in `vcx/Sources/VCX/main.swift`), added beside the application
//! and Edit menus that `vcx_shell::menu::install` puts in the menu bar. Its items call back into the app.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{MainThreadMarker, NSString};

pub const FILE: &str = "File";
/// Swift's ⌘Q item: it closes the front session, never the whole app.
const CLOSE_SESSION: &str = "Close Session";
const CLOSE_NOW_KEY: &str = "k";
const ABOUT: &str = "About Vibe Code X";
/// Swift's last Edit item, after a separator: it opens or closes the front window's find bar.
const FIND: &str = "Find";
const FIND_KEY: &str = "f";
/// The application menu holds index 0; the File menu follows it, as in the Swift app.
const FILE_MENU_INDEX: isize = 1;
const COMMAND: NSEventModifierFlags = NSEventModifierFlags::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    NewWindow,
    OpenProject,
    /// ⌘W and the close button: the window goes, its session runs on and the task bar brings it back.
    DetachWindow,
    /// ⌘Q (Close Session): the front session ends, asking first while it works.
    CloseWindow,
    /// Swift's ⌘K: the front session closes at once, its agent at work or not.
    CloseNow,
    /// Swift's ⌘F in the Edit menu: the front window's find bar opens, or closes if open.
    Find,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub title: &'static str,
    pub key: &'static str,
    pub modifiers: NSEventModifierFlags,
    pub action: MenuAction,
}

/// A capital key implies Shift, as in AppKit: "N" with Command is ⇧⌘N.
pub fn file_entries() -> [Entry; 3] {
    [
        Entry { title: "New Window", key: "N", modifiers: COMMAND, action: MenuAction::NewWindow },
        Entry { title: "Open Project…", key: "o", modifiers: COMMAND, action: MenuAction::OpenProject },
        Entry { title: "Close Window", key: "w", modifiers: COMMAND, action: MenuAction::DetachWindow },
    ]
}

fn selector(action: MenuAction) -> Sel {
    match action {
        MenuAction::NewWindow => sel!(newWindow:),
        MenuAction::OpenProject => sel!(openProject:),
        MenuAction::DetachWindow => sel!(detachWindow:),
        MenuAction::CloseWindow => sel!(closeWindow:),
        MenuAction::CloseNow => sel!(closeNow:),
        MenuAction::Find => sel!(toggleFind:),
    }
}

struct TargetIvars {
    act: Box<dyn Fn(MenuAction)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `FileMenuTarget` does not implement `Drop`.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "VCXFileMenuTarget"]
    #[ivars = TargetIvars]
    struct FileMenuTarget;

    impl FileMenuTarget {
        // SAFETY: an action message takes the sender and returns nothing.
        #[unsafe(method(newWindow:))]
        fn new_window(&self, _sender: Option<&AnyObject>) {
            (self.ivars().act)(MenuAction::NewWindow);
        }

        // SAFETY: as above.
        #[unsafe(method(openProject:))]
        fn open_project(&self, _sender: Option<&AnyObject>) {
            (self.ivars().act)(MenuAction::OpenProject);
        }

        // SAFETY: as above.
        #[unsafe(method(detachWindow:))]
        fn detach_window(&self, _sender: Option<&AnyObject>) {
            (self.ivars().act)(MenuAction::DetachWindow);
        }

        // SAFETY: as above.
        #[unsafe(method(closeWindow:))]
        fn close_window(&self, _sender: Option<&AnyObject>) {
            (self.ivars().act)(MenuAction::CloseWindow);
        }

        // SAFETY: as above.
        #[unsafe(method(closeNow:))]
        fn close_now(&self, _sender: Option<&AnyObject>) {
            (self.ivars().act)(MenuAction::CloseNow);
        }

        // SAFETY: as above.
        #[unsafe(method(toggleFind:))]
        fn toggle_find(&self, _sender: Option<&AnyObject>) {
            (self.ivars().act)(MenuAction::Find);
        }

        // SAFETY: `validateMenuItem:` takes the item and returns a BOOL.
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, _item: &NSMenuItem) -> bool {
            true
        }
    }
);

impl FileMenuTarget {
    fn new(mtm: MainThreadMarker, act: Box<dyn Fn(MenuAction)>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TargetIvars { act });
        // SAFETY: NSObject's `init` takes nothing and returns the initialised object.
        unsafe { msg_send![super(this), init] }
    }
}

thread_local! {
    // A menu item holds its target weakly, so the target lives here for the app's life.
    static TARGET: RefCell<Option<Retained<FileMenuTarget>>> = const { RefCell::new(None) };
}

/// Inserts the File menu after the application menu; each item calls `act` with its action.
pub fn install(mtm: MainThreadMarker, act: impl Fn(MenuAction) + 'static) {
    let target = FileMenuTarget::new(mtm, Box::new(act));
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(FILE));
    for entry in file_entries() {
        // SAFETY: each selector is a method of `FileMenuTarget` taking the sender, and the item targets it.
        let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(entry.title), Some(selector(entry.action)), &NSString::from_str(entry.key)) };
        item.setKeyEquivalentModifierMask(entry.modifiers);
        // SAFETY: the target is a `FileMenuTarget`, which answers every selector these items send.
        unsafe { item.setTarget(Some(&target)) };
        menu.addItem(&item);
    }
    let holder = NSMenuItem::new(mtm);
    holder.setTitle(&NSString::from_str(FILE));
    holder.setSubmenu(Some(&menu));

    let application = NSApplication::sharedApplication(mtm);
    let bar = application.mainMenu().unwrap_or_else(|| {
        let bar = NSMenu::new(mtm);
        application.setMainMenu(Some(&bar));
        bar
    });
    if let Some(previous) = bar.itemWithTitle(&NSString::from_str(FILE)) {
        bar.removeItem(&previous);
    }
    bar.insertItem_atIndex(&holder, FILE_MENU_INDEX.min(bar.numberOfItems()));
    close_session_on_q(&bar, &target);
    find_last_in_edit(&bar, &target);
    about_first(&bar, mtm);
    TARGET.with(|slot| *slot.borrow_mut() = Some(target));
}

fn find_last_in_edit(bar: &NSMenu, target: &FileMenuTarget) {
    let Some(edit) = bar.itemWithTitle(&NSString::from_str(vcx_shell::menu::EDIT)).and_then(|holder| holder.submenu()) else { return };
    if edit.itemWithTitle(&NSString::from_str(FIND)).is_some() {
        return;
    }
    let mtm = MainThreadMarker::from(target);
    edit.addItem(&NSMenuItem::separatorItem(mtm));
    // SAFETY: `toggleFind:` is a method of `FileMenuTarget` taking the sender, and the item targets it.
    let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(FIND), Some(selector(MenuAction::Find)), &NSString::from_str(FIND_KEY)) };
    item.setKeyEquivalentModifierMask(COMMAND);
    // SAFETY: as in `install`.
    unsafe { item.setTarget(Some(target)) };
    edit.addItem(&item);
}

/// Sends the action of the item titled `title`, in whichever menu holds it, as a click on it would; false if none.
pub fn perform(mtm: MainThreadMarker, title: &str) -> bool {
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else { return false };
    let title = NSString::from_str(title);
    for menu in (0..bar.numberOfItems()).filter_map(|index| bar.itemAtIndex(index)?.submenu()) {
        let index = menu.indexOfItemWithTitle(&title);
        if index >= 0 {
            menu.performActionForItemAtIndex(index);
            return true;
        }
    }
    false
}

/// The application menu's Quit item (⌘Q) becomes Close Session, as in the Swift app; the app quits once its last
/// window closes. A second Close Session on ⌘K follows it, which never asks first.
fn close_session_on_q(bar: &NSMenu, target: &FileMenuTarget) {
    let Some(application) = bar.itemAtIndex(0).and_then(|item| item.submenu()) else { return };
    for index in 0..application.numberOfItems() {
        let Some(item) = application.itemAtIndex(index) else { continue };
        if item.action() == Some(sel!(terminate:)) {
            item.setTitle(&NSString::from_str(CLOSE_SESSION));
            // SAFETY: `closeWindow:` and `closeNow:` are methods of `FileMenuTarget`, which both items target.
            unsafe {
                item.setAction(Some(selector(MenuAction::CloseWindow)));
                item.setTarget(Some(target));
                let now = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(MainThreadMarker::from(target)), &NSString::from_str(CLOSE_SESSION), Some(selector(MenuAction::CloseNow)), &NSString::from_str(CLOSE_NOW_KEY));
                now.setKeyEquivalentModifierMask(COMMAND);
                now.setTarget(Some(target));
                // Out of sight as in Swift: the key alone closes at once, the menu offers the asking ⌘Q.
                now.setHidden(true);
                now.setAllowsKeyEquivalentWhenHidden(true);
                application.insertItem_atIndex(&now, index + 1);
            }
            return;
        }
    }
}

/// The application menu opens on About, the standard panel with the bundle's name, version and icon, as in Swift.
fn about_first(bar: &NSMenu, mtm: MainThreadMarker) {
    let Some(application) = bar.itemAtIndex(0).and_then(|item| item.submenu()) else { return };
    let title = NSString::from_str(ABOUT);
    if application.itemWithTitle(&title).is_some() {
        return;
    }
    // SAFETY: no target: the action goes up the responder chain to NSApplication, which answers it.
    let about = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &title, Some(sel!(orderFrontStandardAboutPanel:)), &NSString::from_str("")) };
    application.insertItem_atIndex(&NSMenuItem::separatorItem(mtm), 0);
    application.insertItem_atIndex(&about, 0);
}

/// The menu bar as titles, keys and actions, for the app's report.
pub fn outline(mtm: MainThreadMarker) -> serde_json::Value {
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else { return serde_json::Value::Null };
    let items = |menu: &NSMenu| -> Vec<serde_json::Value> {
        (0..menu.numberOfItems()).filter_map(|index| menu.itemAtIndex(index)).filter(|item| !item.isSeparatorItem()).map(|item| {
            let action = item.action().map(|action| action.name().to_string_lossy().into_owned());
            let mut described = serde_json::json!({"title": item.title().to_string(), "key": item.keyEquivalent().to_string(), "action": action});
            if item.isHidden() {
                described["hidden"] = serde_json::Value::Bool(true);
            }
            described
        }).collect()
    };
    (0..bar.numberOfItems()).filter_map(|index| bar.itemAtIndex(index)).map(|holder| {
        serde_json::json!({"title": holder.submenu().map(|menu| menu.title().to_string()), "items": holder.submenu().map(|menu| items(&menu))})
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_the_swift_file_menu_titles_keys_and_modifiers() {
        let expected = [("New Window", "N", COMMAND), ("Open Project…", "o", COMMAND), ("Close Window", "w", COMMAND)];

        let offered: Vec<(&str, &str, NSEventModifierFlags)> = file_entries().iter().map(|entry| (entry.title, entry.key, entry.modifiers)).collect();

        assert_eq!(offered, expected);
    }

    #[test]
    fn sends_each_entry_to_its_own_action_selector() {
        let entries = file_entries();

        let routed: Vec<(MenuAction, Sel)> = entries.iter().map(|entry| (entry.action, selector(entry.action))).collect();

        let expected = [(MenuAction::NewWindow, sel!(newWindow:)), (MenuAction::OpenProject, sel!(openProject:)), (MenuAction::DetachWindow, sel!(detachWindow:))];
        assert_eq!(routed, expected);
    }
}
