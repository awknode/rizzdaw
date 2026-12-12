use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use rizz_ui::app_shell::docks::Sample;

const MAX_DEPTH: usize = 12;
const MAX_FILES: usize = 10_000;
const MAX_ENTRIES: usize = 50_000;

#[derive(Default)]
pub(super) struct Index {
    pub samples: Vec<Sample>,
    pub partial: bool,
    visited: usize,
}

pub(super) fn scan(root: &Path, cancel: &AtomicBool) -> Result<Index, String> {
    if !fs::symlink_metadata(root).is_ok_and(|meta| meta.is_dir()) {
        return Err("Folder unavailable or linked".into());
    }
    let mut index = Index::default();
    index.visit(root, root, 0, cancel)?;
    index.samples.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(index)
}

impl Index {
    fn visit(
        &mut self,
        root: &Path,
        folder: &Path,
        depth: usize,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if depth == 0 => return Err(error.to_string()),
            Err(_) => {
                self.partial = true;
                return Ok(());
            }
        };
        for item in entries {
            if cancel.load(Relaxed) {
                return Err("Cancelled".into());
            }
            if self.visited >= MAX_ENTRIES || self.samples.len() >= MAX_FILES {
                self.partial = true;
                break;
            }
            self.visited += 1;
            let Ok((entry, kind)) = item.and_then(|entry| Ok((entry.path(), entry.file_type()?)))
            else {
                self.partial = true;
                continue;
            };
            // DirEntry::file_type does not follow symlinks.
            if kind.is_dir() {
                if depth < MAX_DEPTH {
                    self.visit(root, &entry, depth + 1, cancel)?;
                } else {
                    self.partial = true;
                }
            } else if kind.is_file()
                && entry
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        ["wav", "flac", "ogg", "mp3"]
                            .iter()
                            .any(|format| ext.eq_ignore_ascii_case(format))
                    })
            {
                let Some(path) = entry.to_str() else {
                    self.partial = true;
                    continue;
                };
                let relative = entry
                    .strip_prefix(root)
                    .ok()
                    .and_then(Path::to_str)
                    .unwrap_or(path);
                self.samples.push(Sample::new(path.to_owned(), relative));
            }
        }
        Ok(())
    }
}
