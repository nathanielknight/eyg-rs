#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Variable(String),
    Lambda {
        param: String,
        body: Box<Expr>,
    },
    Apply {
        func: Box<Expr>,
        arg: Box<Expr>,
    },
    Let {
        name: String,
        value: Box<Expr>,
        then: Box<Expr>,
    },
    Integer(i64),
    String(String),
    Binary(Vec<u8>),
    Builtin(String),
    Tail,
    Cons,
    Empty,
    Extend(String),
    Select(String),
    Overwrite(String),
    Tag(String),
    Case(String),
    NoCases,
    Perform(String),
    Handle(String),
    Vacant,
    Reference(String),
    Release {
        package: String,
        release: Option<i64>,
        cid: Option<String>,
    },
}

impl Drop for Expr {
    fn drop(&mut self) {
        let mut stack = Vec::new();
        self.push_children(&mut stack);
        while let Some(mut node) = stack.pop() {
            node.push_children(&mut stack);
        }
    }
}

impl Expr {
    fn push_children(&mut self, stack: &mut Vec<Expr>) {
        match self {
            Expr::Lambda { body, .. } => {
                let child = std::mem::replace(body, Box::new(Expr::Vacant));
                stack.push(*child);
            }
            Expr::Apply { func, arg } => {
                let f = std::mem::replace(func, Box::new(Expr::Vacant));
                let a = std::mem::replace(arg, Box::new(Expr::Vacant));
                stack.push(*f);
                stack.push(*a);
            }
            Expr::Let { value, then, .. } => {
                let v = std::mem::replace(value, Box::new(Expr::Vacant));
                let t = std::mem::replace(then, Box::new(Expr::Vacant));
                stack.push(*v);
                stack.push(*t);
            }
            Expr::Variable(_)
            | Expr::Integer(_)
            | Expr::String(_)
            | Expr::Binary(_)
            | Expr::Builtin(_)
            | Expr::Tail
            | Expr::Cons
            | Expr::Empty
            | Expr::Extend(_)
            | Expr::Select(_)
            | Expr::Overwrite(_)
            | Expr::Tag(_)
            | Expr::Case(_)
            | Expr::NoCases
            | Expr::Perform(_)
            | Expr::Handle(_)
            | Expr::Vacant
            | Expr::Reference(_)
            | Expr::Release { .. } => {}
        }
    }
}
