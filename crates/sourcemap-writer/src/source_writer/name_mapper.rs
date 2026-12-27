const NAME_MEMORY_SIZE: usize = 10;

pub struct NameMapper {
    all_list: Vec<String>,
    /// Indices in `all_list` of recently used names, the most recently used one first.
    /// Only the first `recent_len` elements are in use.
    recent: [usize; NAME_MEMORY_SIZE],
    recent_len: usize,
}

impl NameMapper {
    pub fn new() -> Self {
        NameMapper {
            all_list: vec![],
            recent: [0; NAME_MEMORY_SIZE],
            recent_len: 0,
        }
    }
    pub fn into_names(self) -> Vec<String> {
        self.all_list
    }
    /// Get mapping for given name.
    pub fn map_name(&mut self, name: &str) -> usize {
        let recent = &mut self.recent[..self.recent_len];
        if let Some(pos) = recent.iter().position(|&idx| self.all_list[idx] == name) {
            recent[..=pos].rotate_right(1);
            return recent[0];
        }
        let new_idx = self.all_list.len();
        self.all_list.push(name.to_owned());
        // If the list is full, this overwrites the least recently used name.
        self.recent_len = (self.recent_len + 1).min(NAME_MEMORY_SIZE);
        self.recent[..self.recent_len].rotate_right(1);
        self.recent[0] = new_idx;
        new_idx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_index_of_remembered_name() {
        let mut mapper = NameMapper::new();
        assert_eq!(mapper.map_name("a"), 0);
        assert_eq!(mapper.map_name("b"), 1);
        assert_eq!(mapper.map_name("a"), 0);
        assert_eq!(mapper.map_name("b"), 1);
        assert_eq!(mapper.into_names(), ["a", "b"]);
    }

    #[test]
    fn forgets_least_recently_used_name() {
        let mut mapper = NameMapper::new();
        for (idx, name) in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]
            .into_iter()
            .enumerate()
        {
            assert_eq!(mapper.map_name(name), idx);
        }
        // "a" becomes the most recently used name, so "b" is the one to be forgotten.
        assert_eq!(mapper.map_name("a"), 0);
        assert_eq!(mapper.map_name("k"), 10);
        assert_eq!(mapper.map_name("a"), 0);
        assert_eq!(mapper.map_name("b"), 11);
        // "b" took the place of "c".
        assert_eq!(mapper.map_name("d"), 3);
        assert_eq!(mapper.map_name("c"), 12);
        assert_eq!(
            mapper.into_names(),
            [
                "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "b", "c"
            ]
        );
    }
}
