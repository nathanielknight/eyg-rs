use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Symbol(pub u32);

/// Pre-interned well-known symbols used by builtins and runtime values.
#[derive(Debug, Clone, Copy)]
pub struct WellKnownSymbols {
    pub head: Symbol,
    pub tail: Symbol,
    pub pre: Symbol,
    pub post: Symbol,
    pub ok: Symbol,
    pub error: Symbol,
    pub r#true: Symbol,
    pub r#false: Symbol,
    pub lt: Symbol,
    pub eq: Symbol,
    pub gt: Symbol,
}

#[derive(Debug, Clone)]
pub struct Interner {
    to_sym: HashMap<String, Symbol>,
    to_str: Vec<String>,
    pub well_known: WellKnownSymbols,
}

impl Interner {
    pub fn new() -> Self {
        let mut to_sym = HashMap::new();
        let mut to_str = Vec::new();
        let mut intern_init = |s: &str| -> Symbol {
            let id = Symbol(to_str.len() as u32);
            to_str.push(s.to_string());
            to_sym.insert(s.to_string(), id);
            id
        };

        let well_known = WellKnownSymbols {
            head: intern_init("head"),
            tail: intern_init("tail"),
            pre: intern_init("pre"),
            post: intern_init("post"),
            ok: intern_init("Ok"),
            error: intern_init("Error"),
            r#true: intern_init("True"),
            r#false: intern_init("False"),
            lt: intern_init("Lt"),
            eq: intern_init("Eq"),
            gt: intern_init("Gt"),
        };

        Self {
            to_sym,
            to_str,
            well_known,
        }
    }

    pub fn intern(&mut self, s: &str) -> Symbol {
        if let Some(&sym) = self.to_sym.get(s) {
            return sym;
        }
        let id = Symbol(self.to_str.len() as u32);
        self.to_str.push(s.to_string());
        self.to_sym.insert(s.to_string(), id);
        id
    }

    pub fn lookup(&self, s: &str) -> Option<Symbol> {
        self.to_sym.get(s).copied()
    }

    pub fn resolve(&self, sym: Symbol) -> &str {
        &self.to_str[sym.0 as usize]
    }
}

impl Default for Interner {
    fn default() -> Self {
        Self::new()
    }
}
