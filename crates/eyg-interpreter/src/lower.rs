use eyg_ir::Expr;

use crate::intern::{Interner, Symbol};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltinId {
    Equal,
    Fix,
    Fixed,
    IntAdd,
    IntSubtract,
    IntMultiply,
    IntDivide,
    IntCompare,
    IntAbsolute,
    IntParse,
    IntToString,
    StringAppend,
    StringSplit,
    StringSplitOnce,
    StringReplace,
    StringUppercase,
    StringLowercase,
    StringStartsWith,
    StringEndsWith,
    StringLength,
    StringToBinary,
    StringFromBinary,
    BinaryFromIntegers,
    BinarySize,
    BinaryCompare,
    BinaryConcat,
    BinaryFold,
    ListPop,
    ListFold,
}

impl BuiltinId {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "equal" => Some(Self::Equal),
            "fix" => Some(Self::Fix),
            "fixed" => Some(Self::Fixed),
            "int_add" => Some(Self::IntAdd),
            "int_subtract" => Some(Self::IntSubtract),
            "int_multiply" => Some(Self::IntMultiply),
            "int_divide" => Some(Self::IntDivide),
            "int_compare" => Some(Self::IntCompare),
            "int_absolute" => Some(Self::IntAbsolute),
            "int_parse" => Some(Self::IntParse),
            "int_to_string" => Some(Self::IntToString),
            "string_append" => Some(Self::StringAppend),
            "string_split" => Some(Self::StringSplit),
            "string_split_once" => Some(Self::StringSplitOnce),
            "string_replace" => Some(Self::StringReplace),
            "string_uppercase" => Some(Self::StringUppercase),
            "string_lowercase" => Some(Self::StringLowercase),
            "string_starts_with" => Some(Self::StringStartsWith),
            "string_ends_with" => Some(Self::StringEndsWith),
            "string_length" => Some(Self::StringLength),
            "string_to_binary" => Some(Self::StringToBinary),
            "string_from_binary" => Some(Self::StringFromBinary),
            "binary_from_integers" => Some(Self::BinaryFromIntegers),
            "binary_size" => Some(Self::BinarySize),
            "binary_compare" => Some(Self::BinaryCompare),
            "binary_concat" => Some(Self::BinaryConcat),
            "binary_fold" => Some(Self::BinaryFold),
            "list_pop" => Some(Self::ListPop),
            "list_fold" => Some(Self::ListFold),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::Fix => "fix",
            Self::Fixed => "fixed",
            Self::IntAdd => "int_add",
            Self::IntSubtract => "int_subtract",
            Self::IntMultiply => "int_multiply",
            Self::IntDivide => "int_divide",
            Self::IntCompare => "int_compare",
            Self::IntAbsolute => "int_absolute",
            Self::IntParse => "int_parse",
            Self::IntToString => "int_to_string",
            Self::StringAppend => "string_append",
            Self::StringSplit => "string_split",
            Self::StringSplitOnce => "string_split_once",
            Self::StringReplace => "string_replace",
            Self::StringUppercase => "string_uppercase",
            Self::StringLowercase => "string_lowercase",
            Self::StringStartsWith => "string_starts_with",
            Self::StringEndsWith => "string_ends_with",
            Self::StringLength => "string_length",
            Self::StringToBinary => "string_to_binary",
            Self::StringFromBinary => "string_from_binary",
            Self::BinaryFromIntegers => "binary_from_integers",
            Self::BinarySize => "binary_size",
            Self::BinaryCompare => "binary_compare",
            Self::BinaryConcat => "binary_concat",
            Self::BinaryFold => "binary_fold",
            Self::ListPop => "list_pop",
            Self::ListFold => "list_fold",
        }
    }

    pub fn arity(self) -> u8 {
        match self {
            Self::Fix
            | Self::Fixed
            | Self::IntAbsolute
            | Self::IntParse
            | Self::IntToString
            | Self::StringUppercase
            | Self::StringLowercase
            | Self::StringLength
            | Self::StringToBinary
            | Self::StringFromBinary
            | Self::BinaryFromIntegers
            | Self::BinarySize
            | Self::ListPop => 1,

            Self::Equal
            | Self::IntAdd
            | Self::IntSubtract
            | Self::IntMultiply
            | Self::IntDivide
            | Self::IntCompare
            | Self::StringAppend
            | Self::StringSplit
            | Self::StringSplitOnce
            | Self::StringStartsWith
            | Self::StringEndsWith
            | Self::BinaryCompare
            | Self::BinaryConcat => 2,

            Self::StringReplace | Self::BinaryFold | Self::ListFold => 3,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Node {
    /// Bound variable at de Bruijn index (0 = innermost).
    Var(u32),
    /// Unbound variable, detected at lowering time and reported at eval time.
    UnboundVar(Symbol),
    Lambda {
        body: NodeId,
    },
    Apply {
        func: NodeId,
        arg: NodeId,
    },
    Let {
        value: NodeId,
        then: NodeId,
    },
    Integer(i64),
    String(String),
    Binary(Vec<u8>),
    Builtin(BuiltinId),
    UndefinedBuiltin(Symbol),
    Tail,
    Cons,
    Empty,
    Extend(Symbol),
    Select(Symbol),
    Overwrite(Symbol),
    Tag(Symbol),
    Case(Symbol),
    NoCases,
    Perform(Symbol),
    Handle(Symbol),
    Vacant,
    Reference(String),
    Release {
        package: String,
        release: Option<i64>,
    },

    // Fused saturated primitive / builtin applications
    FusedTag(Symbol, NodeId),
    FusedPerform(Symbol, NodeId),
    FusedSelect(Symbol, NodeId),
    FusedCons(NodeId, NodeId),
    FusedExtend(Symbol, NodeId, NodeId),
    FusedOverwrite(Symbol, NodeId, NodeId),
    FusedBuiltin1(BuiltinId, NodeId),
    FusedBuiltin2(BuiltinId, NodeId, NodeId),
}

#[derive(Debug, Clone)]
pub struct Program {
    pub nodes: Vec<Node>,
    pub root: NodeId,
    pub interner: Interner,
}

impl Program {
    pub fn lower(expr: &Expr) -> Self {
        let mut lowerer = Lowerer {
            nodes: Vec::new(),
            interner: Interner::new(),
            scope: Vec::new(),
        };
        let root = lowerer.lower_expr(expr);
        Program {
            nodes: lowerer.nodes,
            root,
            interner: lowerer.interner,
        }
    }

    #[inline]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0 as usize]
    }
}

struct Lowerer {
    nodes: Vec<Node>,
    interner: Interner,
    scope: Vec<Symbol>,
}

impl Lowerer {
    fn push(&mut self, node: Node) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(node);
        id
    }

    fn lower_expr(&mut self, expr: &Expr) -> NodeId {
        enum Work<'a> {
            Visit(&'a Expr),
            Lambda,
            LetValue(&'a str, &'a Expr),
            LetThen(NodeId),
            Apply,
        }
        let mut work = vec![Work::Visit(expr)];
        let mut results = Vec::new();
        while let Some(task) = work.pop() {
            match task {
                Work::Visit(expr) => match expr {
                    Expr::Lambda { param, body } => {
                        self.scope.push(self.interner.intern(param));
                        work.push(Work::Lambda);
                        work.push(Work::Visit(body));
                    }
                    Expr::Let { name, value, then } => {
                        work.push(Work::LetValue(name, then));
                        work.push(Work::Visit(value));
                    }
                    Expr::Apply { func, arg } => {
                        work.push(Work::Apply);
                        work.push(Work::Visit(arg));
                        work.push(Work::Visit(func));
                    }
                    Expr::Variable(name) => {
                        let sym = self.interner.intern(name);
                        let node = match self.scope.iter().rposition(|&s| s == sym) {
                            Some(pos) => Node::Var((self.scope.len() - 1 - pos) as u32),
                            None => Node::UnboundVar(sym),
                        };
                        results.push(self.push(node));
                    }
                    _ => {
                        let id = self.lower_leaf(expr);
                        results.push(id);
                    }
                },
                Work::Lambda => {
                    self.scope.pop();
                    let body = results.pop().unwrap();
                    results.push(self.push(Node::Lambda { body }));
                }
                Work::LetValue(name, then) => {
                    let value = results.pop().unwrap();
                    self.scope.push(self.interner.intern(name));
                    work.push(Work::LetThen(value));
                    work.push(Work::Visit(then));
                }
                Work::LetThen(value) => {
                    self.scope.pop();
                    let then = results.pop().unwrap();
                    results.push(self.push(Node::Let { value, then }));
                }
                Work::Apply => {
                    let arg = results.pop().unwrap();
                    let func = results.pop().unwrap();
                    let node = match self.nodes[func.0 as usize] {
                        Node::Tag(l) => Node::FusedTag(l, arg),
                        Node::Perform(l) => Node::FusedPerform(l, arg),
                        Node::Select(l) => Node::FusedSelect(l, arg),
                        Node::Builtin(id) if id.arity() == 1 => Node::FusedBuiltin1(id, arg),
                        Node::Apply {
                            func: inner,
                            arg: first,
                        } => match self.nodes[inner.0 as usize] {
                            Node::Cons => Node::FusedCons(first, arg),
                            Node::Extend(l) => Node::FusedExtend(l, first, arg),
                            Node::Overwrite(l) => Node::FusedOverwrite(l, first, arg),
                            Node::Builtin(id) if id.arity() == 2 => {
                                Node::FusedBuiltin2(id, first, arg)
                            }
                            _ => Node::Apply { func, arg },
                        },
                        _ => Node::Apply { func, arg },
                    };
                    results.push(self.push(node));
                }
            }
        }
        results.pop().unwrap()
    }

    fn lower_leaf(&mut self, expr: &Expr) -> NodeId {
        match expr {
            Expr::Integer(n) => self.push(Node::Integer(*n)),
            Expr::String(s) => self.push(Node::String(s.clone())),
            Expr::Binary(b) => self.push(Node::Binary(b.clone())),
            Expr::Builtin(name) => {
                if let Some(id) = BuiltinId::from_name(name) {
                    self.push(Node::Builtin(id))
                } else {
                    let sym = self.interner.intern(name);
                    self.push(Node::UndefinedBuiltin(sym))
                }
            }
            Expr::Tail => self.push(Node::Tail),
            Expr::Cons => self.push(Node::Cons),
            Expr::Empty => self.push(Node::Empty),
            Expr::Extend(l) => {
                let sym = self.interner.intern(l);
                self.push(Node::Extend(sym))
            }
            Expr::Select(l) => {
                let sym = self.interner.intern(l);
                self.push(Node::Select(sym))
            }
            Expr::Overwrite(l) => {
                let sym = self.interner.intern(l);
                self.push(Node::Overwrite(sym))
            }
            Expr::Tag(l) => {
                let sym = self.interner.intern(l);
                self.push(Node::Tag(sym))
            }
            Expr::Case(l) => {
                let sym = self.interner.intern(l);
                self.push(Node::Case(sym))
            }
            Expr::NoCases => self.push(Node::NoCases),
            Expr::Perform(l) => {
                let sym = self.interner.intern(l);
                self.push(Node::Perform(sym))
            }
            Expr::Handle(l) => {
                let sym = self.interner.intern(l);
                self.push(Node::Handle(sym))
            }
            Expr::Vacant => self.push(Node::Vacant),
            Expr::Reference(cid) => self.push(Node::Reference(cid.clone())),
            Expr::Release {
                package, release, ..
            } => self.push(Node::Release {
                package: package.clone(),
                release: *release,
            }),
            _ => unreachable!("compound expression handled by work stack"),
        }
    }
}
