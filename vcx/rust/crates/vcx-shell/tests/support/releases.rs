//! How many mouse buttons and keys the page has seen released. AppKit hands a click or a key to WebKit's web process,
//! which runs it after scripts evaluated sooner: a check read at once could still find the page before it, so a test
//! that sends input waits for this count to move.

/// Set before the page's own scripts, so none can stop it first. Both ends of a click: a press the page cancels has no
/// mouseup, and WebKit now and then sends a click's mouseup without its pointerup. They run in one task, so a script
/// never reads the count between the two.
pub const COUNT: &str = "window.vcxReleases = 0; ['pointerup', 'mouseup', 'keyup'].forEach(kind => addEventListener(kind, () => window.vcxReleases++, true));";
pub const READ: &str = "window.vcxReleases";
