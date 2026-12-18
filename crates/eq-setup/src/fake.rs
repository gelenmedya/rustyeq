//! An in-memory machine for the tests: a registry, a file system and a service that only counts its restarts. Case does not
//! matter in key or value names, as in the real registry.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::system::{RegValue, SetupError, System};

#[derive(Default)]
pub struct Fake {
    /// lower-cased key -> (lower-cased value name -> (name as written, value))
    pub keys: BTreeMap<String, BTreeMap<String, (String, RegValue)>>,
    pub files: BTreeMap<PathBuf, Vec<u8>>,
    pub dirs: BTreeSet<PathBuf>,
    /// Keys whose values cannot be set until ownership is taken.
    pub locked_keys: BTreeSet<String>,
    pub ownership_taken: Vec<String>,
    /// Folders a running process holds: no copy into them over an existing file, no delete.
    pub pinned_dirs: BTreeSet<PathBuf>,
    pub restarts: u32,
    pub acl_granted: Vec<PathBuf>,
}

fn lk(s: &str) -> String {
    s.to_ascii_lowercase()
}

impl Fake {
    pub fn set_str(&mut self, key: &str, name: &str, v: &str) {
        self.reg_set(key, name, RegValue::Str(v.to_string())).unwrap();
    }
    pub fn set_dword(&mut self, key: &str, name: &str, v: u32) {
        self.reg_set(key, name, RegValue::Dword(v)).unwrap();
    }
    pub fn get_str(&self, key: &str, name: &str) -> Option<String> {
        crate::system::get_str(self, key, name)
    }
    pub fn get_dword(&self, key: &str, name: &str) -> Option<u32> {
        crate::system::get_dword(self, key, name)
    }
    pub fn add_file(&mut self, path: &Path, bytes: &[u8]) {
        self.files.insert(path.to_path_buf(), bytes.to_vec());
        let mut p = path.parent();
        while let Some(d) = p {
            self.dirs.insert(d.to_path_buf());
            p = d.parent();
        }
    }
    fn pinned(&self, path: &Path) -> bool {
        self.pinned_dirs.iter().any(|d| path.starts_with(d))
    }
}

impl System for Fake {
    fn reg_get(&self, key: &str, name: &str) -> Result<Option<RegValue>, SetupError> {
        Ok(self.keys.get(&lk(key)).and_then(|k| k.get(&lk(name))).map(|(_, v)| v.clone()))
    }

    fn reg_set(&mut self, key: &str, name: &str, value: RegValue) -> Result<(), SetupError> {
        if self.locked_keys.contains(&lk(key)) {
            return Err(SetupError::Registry { key: key.to_string(), code: 5 });
        }
        self.keys.entry(lk(key)).or_default().insert(lk(name), (name.to_string(), value));
        Ok(())
    }

    fn reg_delete_value(&mut self, key: &str, name: &str) -> Result<(), SetupError> {
        if self.locked_keys.contains(&lk(key)) {
            return Err(SetupError::Registry { key: key.to_string(), code: 5 });
        }
        if let Some(k) = self.keys.get_mut(&lk(key)) {
            k.remove(&lk(name));
        }
        Ok(())
    }

    fn reg_delete_tree(&mut self, key: &str) -> Result<(), SetupError> {
        let k = lk(key);
        let sub = format!("{k}\\");
        self.keys.retain(|name, _| *name != k && !name.starts_with(&sub));
        Ok(())
    }

    fn reg_subkeys(&self, key: &str) -> Result<Vec<String>, SetupError> {
        let prefix = format!("{}\\", lk(key));
        let mut out: Vec<String> = self
            .keys
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix))
            .map(|rest| rest.split('\\').next().unwrap().to_string())
            .collect();
        out.dedup();
        Ok(out)
    }

    fn reg_key_exists(&self, key: &str) -> bool {
        let k = lk(key);
        let sub = format!("{k}\\");
        self.keys.keys().any(|n| *n == k || n.starts_with(&sub))
    }

    fn reg_writable(&self, key: &str) -> bool {
        !self.locked_keys.contains(&lk(key))
    }

    fn reg_take_ownership(&mut self, key: &str) -> Result<(), SetupError> {
        self.locked_keys.remove(&lk(key));
        self.ownership_taken.push(key.to_string());
        Ok(())
    }

    fn file_exists(&self, path: &Path) -> bool {
        self.files.contains_key(path)
    }

    fn create_dir_all(&mut self, path: &Path) -> Result<(), SetupError> {
        let mut p = Some(path);
        while let Some(d) = p {
            self.dirs.insert(d.to_path_buf());
            p = d.parent();
        }
        Ok(())
    }

    fn grant_data_dir_access(&mut self, path: &Path) -> Result<(), SetupError> {
        self.acl_granted.push(path.to_path_buf());
        Ok(())
    }

    fn copy_file(&mut self, from: &Path, to: &Path) -> Result<(), SetupError> {
        let bytes = self.files.get(from).cloned().ok_or_else(|| SetupError::Io("no source".into()))?;
        if self.pinned(to) && self.files.contains_key(to) {
            return Err(SetupError::Io("in use".into()));
        }
        self.add_file(to, &bytes);
        Ok(())
    }

    fn same_contents(&self, a: &Path, b: &Path) -> bool {
        matches!((self.files.get(a), self.files.get(b)), (Some(x), Some(y)) if x == y)
    }

    fn list_subdirs(&self, path: &Path) -> Vec<String> {
        self.dirs
            .iter()
            .filter(|d| d.parent() == Some(path))
            .filter_map(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect()
    }

    fn remove_dir_all(&mut self, path: &Path) -> Result<(), SetupError> {
        if self.pinned(path) {
            return Err(SetupError::Io("in use".into()));
        }
        self.files.retain(|f, _| !f.starts_with(path));
        self.dirs.retain(|d| !d.starts_with(path));
        Ok(())
    }

    fn read_text(&self, path: &Path) -> Option<String> {
        self.files.get(path).map(|b| String::from_utf8_lossy(b).into_owned())
    }

    fn restart_audio_service(&mut self) -> Result<(), SetupError> {
        self.restarts += 1;
        Ok(())
    }
}
