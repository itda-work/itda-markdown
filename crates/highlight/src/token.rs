//! 토큰과 그 종류(chroma `types.go`).

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::OnceLock;

/// 토큰 종류. 값은 chroma 의 것 그대로다: 천의 자리가 갈래, 백의 자리가 작은 갈래.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TokenType(pub i32);

macro_rules! types {
    ($($name:ident = $value:expr;)*) => {
        #[allow(non_upper_case_globals)]
        impl TokenType {
            $(pub const $name: TokenType = TokenType($value);)*
        }
        #[cfg(test)]
        pub(crate) const NAMED: &[(&str, TokenType)] = &[$((stringify!($name), TokenType::$name),)*];
    };
}

// 코드가 이름으로 부르는 것만 둔다. 모든 종류는 rules.txt 의 T 줄에 있다
types! {
    Ignore = -14;
    Other = -12;
    Error = -11;
    Keyword = 1000;
    Name = 2000;
    NameAttribute = 2001;
    NameFunction = 2300;
    NameVariable = 2200;
    Literal = 3000;
    LiteralString = 3100;
    LiteralStringAffix = 3101;
    LiteralStringDoc = 3107;
    LiteralStringOther = 3113;
    Operator = 4000;
    OperatorWord = 4001;
    Punctuation = 5000;
    Comment = 6000;
    Generic = 7000;
    GenericEmph = 7002;
    GenericStrong = 7008;
    GenericUnderline = 7011;
    Text = 8000;
}

struct Table {
    by_name: HashMap<&'static str, TokenType>,
    // 값 → (이름, StandardTypes 의 class)
    by_value: HashMap<i32, (&'static str, Option<&'static str>)>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = Table { by_name: HashMap::new(), by_value: HashMap::new() };
        for line in crate::rules::DATA.lines() {
            let mut cells = line.split('\t');
            match cells.next() {
                Some("T") => {}
                Some("L") => break, // T 줄은 렉서보다 앞에 있다
                _ => continue,
            }
            let (Some(name), Some(value), Some(class)) = (cells.next(), cells.next(), cells.next()) else { continue };
            let Ok(value) = value.parse() else { continue };
            t.by_name.insert(name, TokenType(value));
            t.by_value.insert(value, (name, (class != "-").then_some(class)));
        }
        t
    })
}

impl TokenType {
    pub(crate) fn from_name(name: &str) -> Option<TokenType> {
        table().by_name.get(name).copied()
    }

    /// 종류의 이름(`KeywordType`). chroma 에 없는 값이면 빈 글.
    pub fn name(self) -> &'static str {
        table().by_value.get(&self.0).map_or("", |v| v.0)
    }

    /// 한 갈래 위의 종류. 맨 위면 0.
    pub fn parent(self) -> TokenType {
        if self.0 % 100 != 0 {
            TokenType(self.0 / 100 * 100)
        } else if self.0 % 1000 != 0 {
            TokenType(self.0 / 1000 * 1000)
        } else {
            TokenType(0)
        }
    }

    /// chroma 의 짧은 class(`kt`). 없으면 위 갈래의 것을 쓴다. 그것도 없으면 `None`, 색이 없는 종류(`Text`)면 빈 글이다.
    pub fn class(self) -> Option<&'static str> {
        let mut t = self;
        while t.0 != 0 {
            if let Some(class) = table().by_value.get(&t.0).and_then(|v| v.1) {
                return Some(class);
            }
            t = t.parent();
        }
        None
    }
}

impl fmt::Debug for TokenType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            "" => write!(f, "TokenType({})", self.0),
            name => f.write_str(name),
        }
    }
}

/// 토큰 하나. 글이 빈 토큰도 나온다(chroma 와 같다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenType,
    pub text: Str,
}

/// 함께 쓰는 글의 한 토막. 토큰마다 글을 복사하지 않으려고 쓴다.
#[derive(Clone)]
pub struct Str {
    src: Rc<str>,
    start: usize,
    end: usize,
}

impl Str {
    pub(crate) fn new(s: &str) -> Str {
        Str { src: Rc::from(s), start: 0, end: s.len() }
    }

    /// 이 토막 안의 `start..end`(바이트).
    pub(crate) fn slice(&self, start: usize, end: usize) -> Str {
        debug_assert!(self.as_str().get(start..end).is_some());
        Str { src: self.src.clone(), start: self.start + start, end: self.start + end }
    }

    pub fn as_str(&self) -> &str {
        &self.src[self.start..self.end]
    }

    /// 토큰들의 글을 하나로 잇는다. 한 글에서 잇달아 나온 토막들이면 복사하지 않는다.
    pub(crate) fn concat(parts: &[Token]) -> Str {
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else { return Str::new("") };
        let (first, last) = (&first.text, &last.text);
        if parts.windows(2).all(|w| Rc::ptr_eq(&w[0].text.src, &w[1].text.src) && w[0].text.end == w[1].text.start) {
            return Str { src: first.src.clone(), start: first.start, end: last.end };
        }
        Str::new(&parts.iter().map(|t| t.text.as_str()).collect::<String>())
    }
}

impl std::ops::Deref for Str {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for Str {
    fn eq(&self, other: &Str) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for Str {}

impl fmt::Debug for Str {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}
