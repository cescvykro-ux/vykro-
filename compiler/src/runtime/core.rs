#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionValue<T> {
    Some(T),
    None,
}

impl<T> OptionValue<T> {
    pub fn is_some(&self) -> bool {
        matches!(self, Self::Some(_))
    }

    pub fn unwrap(self) -> T {
        match self {
            Self::Some(value) => value,
            Self::None => panic!("attempted to unwrap an absent Vykro value"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultValue<T, E> {
    Ok(T),
    Error(E),
}

impl<T, E> ResultValue<T, E> {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok(_))
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }
}
