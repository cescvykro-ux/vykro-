use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub type List<T> = Vec<T>;
pub type Map<K, V> = BTreeMap<K, V>;
pub type Set<T> = BTreeSet<T>;
pub type Queue<T> = VecDeque<T>;

pub fn list<T>() -> List<T> {
    Vec::new()
}

pub fn map<K, V>() -> Map<K, V> {
    BTreeMap::new()
}

pub fn set<T>() -> Set<T> {
    BTreeSet::new()
}

pub fn queue<T>() -> Queue<T> {
    VecDeque::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collections_support_basic_operations() {
        let mut list = list();
        list.push(1);
        assert_eq!(list, vec![1]);

        let mut map = map();
        map.insert("answer", 42);
        assert_eq!(map.get("answer"), Some(&42));

        let mut set = set();
        set.insert(3);
        set.insert(3);
        assert_eq!(set.len(), 1);

        let mut queue = queue();
        queue.push_back(1);
        assert_eq!(queue.pop_front(), Some(1));
    }
}
