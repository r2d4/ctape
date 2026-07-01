use std::collections::BTreeSet;

use crate::diff::Record;

pub(super) struct State {
    records: Vec<Record>,
    observed_threads: BTreeSet<String>,
    attached_threads: BTreeSet<String>,
    failed_threads: BTreeSet<String>,
    active_threads: BTreeSet<String>,
    sequence: u64,
}

impl State {
    pub(super) const fn new() -> Self {
        Self {
            records: Vec::new(),
            observed_threads: BTreeSet::new(),
            attached_threads: BTreeSet::new(),
            failed_threads: BTreeSet::new(),
            active_threads: BTreeSet::new(),
            sequence: 0,
        }
    }

    pub(super) fn observe_thread(&mut self, thread_id: String) {
        self.observed_threads.insert(thread_id);
    }

    pub(super) fn attach_thread(&mut self, thread_id: String) {
        self.observed_threads.insert(thread_id.clone());
        self.failed_threads.remove(&thread_id);
        self.attached_threads.insert(thread_id);
    }

    pub(super) fn fail_thread_attach(&mut self, thread_id: String) {
        self.observed_threads.insert(thread_id.clone());
        self.failed_threads.insert(thread_id);
    }

    pub(super) fn set_thread_active(&mut self, thread_id: String, active: bool) {
        self.observed_threads.insert(thread_id.clone());
        if active {
            self.active_threads.insert(thread_id);
        } else {
            self.active_threads.remove(&thread_id);
        }
    }

    pub(super) fn remove_thread(&mut self, thread_id: &str) {
        self.observed_threads.remove(thread_id);
        self.attached_threads.remove(thread_id);
        self.failed_threads.remove(thread_id);
        self.active_threads.remove(thread_id);
    }

    pub(super) fn push(&mut self, mut record: Record) -> &Record {
        self.sequence = self.sequence.saturating_add(1);
        record.sequence = self.sequence;
        let index = self.records.len();
        self.records.push(record);
        &self.records[index]
    }

    pub(super) fn records_by_sequence(&self) -> &[Record] {
        &self.records
    }

    pub(super) const fn len(&self) -> usize {
        self.records.len()
    }

    pub(super) fn observed_thread_count(&self) -> usize {
        self.observed_threads.len()
    }

    pub(super) fn attached_thread_count(&self) -> usize {
        self.attached_threads.len()
    }

    pub(super) fn failed_thread_count(&self) -> usize {
        self.failed_threads.len()
    }

    pub(super) fn active_thread_count(&self) -> usize {
        self.active_threads.len()
    }
}

#[cfg(test)]
mod tests {
    use super::State;

    #[test]
    fn remove_thread_clears_thread_indexes() {
        let mut state = State::new();

        state.observe_thread("thread-1".to_owned());
        state.attach_thread("thread-1".to_owned());
        state.fail_thread_attach("thread-1".to_owned());
        state.set_thread_active("thread-1".to_owned(), true);
        state.remove_thread("thread-1");

        assert_eq!(state.observed_thread_count(), 0);
        assert_eq!(state.attached_thread_count(), 0);
        assert_eq!(state.failed_thread_count(), 0);
        assert_eq!(state.active_thread_count(), 0);
    }
}
