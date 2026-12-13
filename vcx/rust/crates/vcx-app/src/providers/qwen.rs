use crate::quota::{Line, Quota, Sources};

pub(crate) struct Own;

/// It runs on his own machines, with no quota.
impl Quota for Own {
    fn quick(&self, _sources: &Sources) -> Vec<Line> {
        Vec::new()
    }

    fn read(&self, _sources: &Sources) -> Vec<Line> {
        Vec::new()
    }
}
