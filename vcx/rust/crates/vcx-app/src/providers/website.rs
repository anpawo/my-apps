use crate::quota::{self, Line, Quota, Sources};
use vcx_config::Provider;

/// A website's line is the day's messages to it, which reads at once.
pub(crate) struct Own(pub Provider);

impl Quota for Own {
    fn quick(&self, sources: &Sources) -> Vec<Line> {
        vec![quota::site_line(sources.home, self.0)]
    }

    fn read(&self, sources: &Sources) -> Vec<Line> {
        self.quick(sources)
    }
}
