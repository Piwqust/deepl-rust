//! Past translations and rewrites, newest first, encrypted on disk with DPAPI because they are the
//! owner's own texts.

use serde::{Deserialize, Serialize};

use crate::store::Store;

const FILE: &str = "history.bin";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: u64,
    pub time: u64,
    /// "translate", "correct" or "rephrase".
    pub kind: String,
    pub source: String,
    pub result: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub starred: bool,
}

pub struct History {
    entries: Vec<Entry>,
    next_id: u64,
    dirty: bool,
}

impl History {
    pub fn load(store: &Store) -> History {
        let entries: Vec<Entry> = store
            .read_secret(FILE)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        History { entries, next_id, dirty: false }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Adds an entry. The same source again only moves the old entry to the top, and text that
    /// grows while being typed replaces its own earlier, shorter entry instead of piling up.
    pub fn add(&mut self, mut entry: Entry, limit: usize) {
        if let Some(index) = self.entries.iter().position(|e| e.source == entry.source && e.kind == entry.kind && e.to == entry.to) {
            let old = self.entries.remove(index);
            entry.starred = old.starred;
        } else if let Some(top) = self.entries.first() {
            let typing = top.kind == entry.kind
                && entry.time.saturating_sub(top.time) < 90
                && (entry.source.starts_with(top.source.trim_end()) || top.source.starts_with(entry.source.trim_end()));
            if typing && !top.starred {
                self.entries.remove(0);
            }
        }
        entry.id = self.next_id;
        self.next_id += 1;
        self.entries.insert(0, entry);
        // Starred entries survive the limit.
        while self.entries.len() > limit {
            match self.entries.iter().rposition(|e| !e.starred) {
                Some(index) => {
                    self.entries.remove(index);
                }
                None => break,
            }
        }
        self.dirty = true;
    }

    pub fn remove(&mut self, id: u64) {
        self.entries.retain(|e| e.id != id);
        self.dirty = true;
    }

    pub fn toggle_star(&mut self, id: u64) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.starred = !entry.starred;
            self.dirty = true;
        }
    }

    pub fn clear(&mut self) {
        self.entries.retain(|e| e.starred);
        self.dirty = true;
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn search(&self, query: &str) -> Vec<&Entry> {
        let query = query.trim();
        if query.is_empty() {
            return self.entries.iter().collect();
        }
        let query = query.to_lowercase();
        self.entries
            .iter()
            .filter(|e| e.source.to_lowercase().contains(&query) || e.result.to_lowercase().contains(&query))
            .collect()
    }

    pub fn save(&mut self, store: &Store) {
        if !self.dirty {
            return;
        }
        match serde_json::to_vec(&self.entries) {
            Ok(bytes) => match store.write_secret(FILE, &bytes) {
                Ok(()) => self.dirty = false,
                Err(e) => store.log(&format!("history not saved: {e}")),
            },
            Err(e) => store.log(&format!("history not serialized: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(source: &str) -> Entry {
        // Far apart in time, so the typing rule does not merge them.
        let time = source.bytes().map(u64::from).sum::<u64>() * 1000;
        Entry { id: 0, time, kind: "translate".into(), source: source.into(), result: "r".into(),
            from: "EN".into(), to: "RU".into(), starred: false }
    }

    #[test]
    fn typing_replaces_the_shorter_entry() {
        let store = crate::store::temp_store("typing");
        let mut history = History::load(&store);
        let at = |source: &str, time: u64| Entry { time, ..entry(source) };
        history.add(at("Hel", 100), 10);
        history.add(at("Hello wor", 103), 10);
        history.add(at("Hello world", 105), 10);
        assert_eq!(history.entries().len(), 1);
        assert_eq!(history.entries()[0].source, "Hello world");
        history.add(at("Something else", 106), 10);
        assert_eq!(history.entries().len(), 2);
    }

    #[test]
    fn keeps_newest_first_without_duplicates_and_survives_reload() {
        let store = crate::store::temp_store("history");
        let mut history = History::load(&store);
        history.add(entry("a"), 3);
        history.add(entry("b"), 3);
        history.add(entry("a"), 3);
        assert_eq!(history.entries().iter().map(|e| e.source.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        let first = history.entries()[1].id;
        history.toggle_star(first);
        for s in ["c", "d", "e"] {
            history.add(entry(s), 3);
        }
        assert_eq!(history.entries().len(), 3);
        assert!(history.entries().iter().any(|e| e.source == "b"), "starred entries stay");
        assert_eq!(history.search("D").len(), 1);
        history.save(&store);
        let raw = std::fs::read(store.path(FILE)).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("translate"));
        let reloaded = History::load(&store);
        assert_eq!(reloaded.entries(), history.entries());
        let _ = std::fs::remove_dir_all(store.dir());
    }
}

/// The saved translations as CSV, with DeepL's column names, readable by Excel (UTF-8 with a BOM).
pub fn to_csv(entries: &[&Entry]) -> String {
    fn cell(text: &str) -> String {
        format!("\"{}\"", text.replace('"', "\"\""))
    }
    let mut out = String::from("\u{feff}Исходный язык,Язык перевода,Исходный текст,Переведенный текст\r\n");
    for e in entries {
        let from = if e.from.is_empty() { String::new() } else { crate::lang::name(&e.from) };
        let to = if e.kind == "translate" { crate::lang::name(&e.to) } else { from.clone() };
        out.push_str(&format!("{},{},{},{}\r\n", cell(&from), cell(&to), cell(&e.source), cell(&e.result)));
    }
    out
}

#[cfg(test)]
mod csv_tests {
    use super::{to_csv, Entry};

    #[test]
    fn csv_quotes_cells() {
        let e = Entry { id: 1, time: 0, kind: "translate".into(), source: "Say \"hi\", Bob".into(), result: "Скажи «привет»\nБоб".into(),
            from: "EN".into(), to: "RU".into(), starred: true };
        let csv = to_csv(&[&e]);
        assert!(csv.starts_with('\u{feff}'));
        assert!(csv.contains("\"Say \"\"hi\"\", Bob\""));
        assert!(csv.contains("\"Скажи «привет»\nБоб\""));
    }
}
