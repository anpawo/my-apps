use crate::quota::{Line, Quota, Sources};

pub(crate) struct Own;

/// Its sites' prompts of the day are already lines of their own, with the deep skill's other websites.
impl Quota for Own {
    fn quick(&self, _sources: &Sources) -> Vec<Line> {
        Vec::new()
    }

    fn read(&self, _sources: &Sources) -> Vec<Line> {
        Vec::new()
    }
}
