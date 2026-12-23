//! A macOS banner when a session stops on a question of its own while he looks elsewhere; a click brings its window.

use crate::focus;
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNNotificationSound,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::collections::HashMap;

/// Before the session's id in a banner's identifier: one banner per session, the newer replacing the older.
const WAITING: &str = "waiting.";

/// The state each session was last seen in.
#[derive(Default)]
pub struct Waits(HashMap<String, &'static str>);

#[derive(Debug, Default, PartialEq)]
pub struct News {
    /// Sessions that just stopped on a question.
    pub asking: Vec<String>,
    /// Sessions whose question was answered, or whose window is gone.
    pub answered: Vec<String>,
}

impl Waits {
    /// A window that opens on a question already there (a launch, an update) is no news: it goes from `fresh` to
    /// `waiting`, where a question asked now comes after work.
    pub fn follow<'a>(&mut self, sessions: impl IntoIterator<Item = (&'a str, &'static str)>) -> News {
        let now: HashMap<String, &'static str> = sessions.into_iter().map(|(id, state)| (id.to_owned(), state)).collect();
        let before = std::mem::replace(&mut self.0, now);
        let mut news = News::default();
        for (id, &state) in &self.0 {
            if state == "waiting" && before.get(id).is_some_and(|was| !["waiting", "fresh"].contains(was)) {
                news.asking.push(id.clone());
            }
        }
        news.answered = before.into_iter().filter(|(id, was)| *was == "waiting" && self.0.get(id) != Some(&"waiting")).map(|(id, _)| id).collect();
        news
    }
}

define_class!(
    // SAFETY: NSObject asks nothing of a subclass, and this one holds nothing.
    #[unsafe(super(NSObject))]
    #[name = "VCXBannerClicks"]
    struct Clicks;

    unsafe impl NSObjectProtocol for Clicks {}

    unsafe impl UNUserNotificationCenterDelegate for Clicks {
        // Without it macOS keeps the banner of the app in front to itself, and another VCX window may be the one asking.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(&self, _center: &UNUserNotificationCenter, _notification: &UNNotification, answer: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
            answer.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(&self, _center: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            let identifier = response.notification().request().identifier().to_string();
            if let Some(session) = identifier.strip_prefix(WAITING) {
                focus::post(session);
            }
            done.call(());
        }
    }
);

/// Asks macOS for the right to post, once per install, and takes the clicks. A process outside a bundle has no
/// notification center: asking for it would end it.
pub fn start() {
    let Some(center) = center() else { return };
    // SAFETY: a plain NSObject init.
    let clicks: Retained<Clicks> = unsafe { msg_send![Clicks::alloc(), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*clicks)));
    // The center holds its delegate weakly, and takes clicks for the app's whole life.
    std::mem::forget(clicks);
    center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound, &RcBlock::new(|_, _| {}));
}

pub fn show(session: &str, project: &str, task: &str) {
    let Some(center) = center() else { return };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(project));
    content.setBody(&NSString::from_str(task));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&identifier(session), &content, None);
    center.addNotificationRequest_withCompletionHandler(&request, None);
}

pub fn remove(session: &str) {
    if let Some(center) = center() {
        center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&[identifier(session)]));
    }
}

fn identifier(session: &str) -> Retained<NSString> {
    NSString::from_str(&format!("{WAITING}{session}"))
}

fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier().map(|_| UNUserNotificationCenter::currentNotificationCenter())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announces_a_question_once_and_takes_it_back_when_answered() {
        let mut waits = Waits::default();

        let news = ["working", "waiting", "waiting", "working"].map(|state| waits.follow([("A", state)]));

        let (quiet, asking, answered) = (News::default, News { asking: vec!["A".into()], ..News::default() }, News { answered: vec!["A".into()], ..News::default() });
        assert_eq!(news, [quiet(), asking, quiet(), answered]);
    }

    #[test]
    fn says_nothing_of_a_question_that_was_there_when_the_window_opened() {
        let mut waits = Waits::default();

        let news = ["fresh", "waiting"].map(|state| waits.follow([("A", state)]));

        assert_eq!(news, [News::default(), News::default()]);
    }
}
