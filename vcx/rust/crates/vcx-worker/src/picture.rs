//! The text macOS reads in a picture (Vision), for a prompt that shows its project instead of naming it.

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::path::Path;

// Vision's classes are looked up by name: nothing else would load the framework.
#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {}

const BEST_CANDIDATE: usize = 1;

/// The lines read in the picture at `path`; empty when it holds none or cannot be read.
pub fn text(path: &Path) -> String {
    autoreleasepool(|_| lines(path)).unwrap_or_default().join("\n")
}

fn lines(path: &Path) -> Option<Vec<String>> {
    let (handler, request) = (AnyClass::get(c"VNImageRequestHandler")?, AnyClass::get(c"VNRecognizeTextRequest")?);
    let path = NSString::from_str(path.to_str()?);
    // SAFETY: each message is sent to an object of the class that declares it, with the argument and return types
    // Vision's and Foundation's headers give it; `performRequests` returns once the request holds its results.
    unsafe {
        let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*path];
        let options: Retained<AnyObject> = msg_send![class!(NSDictionary), new];
        let handler: Allocated<AnyObject> = msg_send![handler, alloc];
        let handler: Retained<AnyObject> = msg_send![handler, initWithURL: &*url, options: &*options];
        let request: Retained<AnyObject> = msg_send![request, new];
        // A correction would rewrite the names a table holds (s14, vcx) into dictionary words.
        let () = msg_send![&*request, setUsesLanguageCorrection: false];
        let requests: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*request];
        let read: bool = msg_send![&*handler, performRequests: &*requests, error: std::ptr::null_mut::<*mut AnyObject>()];
        let results: Option<Retained<AnyObject>> = msg_send![&*request, results];
        let results = results.filter(|_| read)?;
        let count: usize = msg_send![&*results, count];
        let line = |index: usize| {
            let observation: Retained<AnyObject> = msg_send![&*results, objectAtIndex: index];
            let candidates: Retained<AnyObject> = msg_send![&*observation, topCandidates: BEST_CANDIDATE];
            let best: Option<Retained<AnyObject>> = msg_send![&*candidates, firstObject];
            let written: Retained<NSString> = msg_send![&*best?, string];
            Some(written.to_string())
        };
        Some((0..count).filter_map(line).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_words_written_in_a_picture_and_nothing_in_a_file_that_is_none() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");

        let read = text(&fixtures.join("picture-words.png"));
        let other = text(&fixtures.join("streams/agy-turn.jsonl"));

        assert!(read.to_lowercase().contains("atlas"), "{read}");
        assert_eq!(other, "");
    }
}
