use kolom_lexer::{NumTok, Token, TokenKind};
use std::rc::Rc;

use crate::ast::*;

const PRIMITIVE_TYPES: &[&str] = &["সংখ্যা", "দশমিক", "লেখা", "বুলিয়ান", "অক্ষর", "ফাঁকা"];

const WIDGETS: &[&str] = &[
    "টেক্সট",
    "বাটন",
    "ইনপুট",
    "ছবি",
    "সারি",
    "কলাম",
    "কার্ড",
    "ডায়ালগ",
    "স্ক্রল",
    "ক্যানভাস",
];

const CONTAINER_WIDGETS: &[&str] = &["সারি", "কলাম", "কার্ড", "ডায়ালগ", "স্ক্রল"];

const SYNC_KEYWORDS: &[&str] = &["অ্যাপ", "ফাংশন", "ধরি", "ধ্রুবক", "ইম্পোর্ট"];

struct P {
    t: Vec<Token>,
    p: usize,
    diags: Vec<Diagnostic>,
    fn_depth: u32,
    loop_depth: u32,
    /// Non-zero while parsing inside a `ডিসপ্লে` block (including any
    /// `যদি`/`লুপ` nested in one, and container-widget bodies). Only there
    /// do the widget names in `WIDGETS` act as keywords — see `parse_stmt`.
    display_depth: u32,
}

pub type Diagnostic = kolom_lexer::Diagnostic;

impl P {
    fn at_eof(&self) -> bool {
        self.p >= self.t.len()
    }

    fn kind(&self) -> Option<&TokenKind> {
        self.t.get(self.p).map(|t| &t.kind)
    }

    fn pos(&self) -> Pos {
        match self.t.get(self.p) {
            Some(t) => Pos {
                line: t.line,
                col: t.col,
            },
            None => self
                .t
                .last()
                .map(|t| Pos {
                    line: t.line,
                    col: t.col,
                })
                .unwrap_or(Pos { line: 1, col: 1 }),
        }
    }

    fn bump(&mut self) {
        if !self.at_eof() {
            self.p += 1;
        }
    }

    fn at_op(&self, s: &str) -> bool {
        matches!(self.kind(), Some(TokenKind::Op(o)) if *o == s)
    }

    fn at_kw(&self, s: &str) -> bool {
        matches!(self.kind(), Some(TokenKind::Kw(k)) if *k == s)
    }

    fn at_nl(&self) -> bool {
        matches!(self.kind(), Some(TokenKind::Newline))
    }

    fn eat_op(&mut self, s: &str) -> bool {
        if self.at_op(s) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eat_kw(&mut self, s: &str) -> bool {
        if self.at_kw(s) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn diag_here(&mut self, msg: String) {
        let pos = self.pos();
        self.diags.push(Diagnostic {
            line: pos.line,
            col: pos.col,
            message: msg,
        });
    }

    fn expect_op(&mut self, s: &str) -> bool {
        if self.eat_op(s) {
            true
        } else {
            self.diag_here(format!("'{}' প্রত্যাশিত", s));
            false
        }
    }

    /// A primitive-type keyword sitting in a *member* position — after
    /// `ইম্পোর্ট`, or as a field name in `তথ্য`/after a `.`. There it can only
    /// Returns `Some(Ident)` when the next token is a keyword that can be used
    /// as a member/field name. In Kolom, most keywords can be field names
    /// because they're always followed by `:` in struct/enum contexts.
    /// Returns `None` when the next token is not a keyword, leaving the
    /// caller's ordinary identifier path to run.
    fn member_keyword(&mut self) -> Option<Ident> {
        if let Some(TokenKind::Kw(k)) = self.kind() {
            // Exclude keywords that are statement starters and could be ambiguous
            // in expression context, but allow them in member position.
            // Since we're always in a struct/enum body expecting `:` next,
            // all keywords are safe here.
            let name = k.to_string();
            let pos = self.pos();
            self.bump();
            return Some(Ident { name, pos });
        }
        None
    }

    /// Like `expect_ident`, but also accepts a primitive-type keyword in the
    /// member positions described on `member_keyword`.
    fn expect_member_name(&mut self, what: &str) -> Option<Ident> {
        if let Some(id) = self.member_keyword() {
            return Some(id);
        }
        self.expect_ident(what)
    }

    fn expect_ident(&mut self, what: &str) -> Option<Ident> {
        if let Some(TokenKind::Ident(name)) = self.kind() {
            let name = name.clone();
            let pos = self.pos();
            self.bump();
            Some(Ident { name, pos })
        } else {
            self.diag_here(format!("{} প্রত্যাশিত", what));
            None
        }
    }

    fn expect_variant_name(&mut self) -> Option<Ident> {
        match self.kind() {
            Some(TokenKind::Ident(name)) => {
                let name = name.clone();
                let pos = self.pos();
                self.bump();
                Some(Ident { name, pos })
            }
            Some(TokenKind::Kw(name)) => {
                let name = name.to_string();
                let pos = self.pos();
                self.bump();
                Some(Ident { name, pos })
            }
            _ => {
                self.diag_here("ভ্যারিয়েন্টের নাম প্রত্যাশিত".to_string());
                None
            }
        }
    }

    fn skip_nl(&mut self) {
        while self.at_nl() {
            self.bump();
        }
    }

    fn recover_stmt(&mut self) {
        loop {
            if self.at_eof() || self.at_op("}") {
                return;
            }
            if self.at_nl() {
                self.bump();
                return;
            }
            if matches!(self.kind(), Some(TokenKind::Kw(k)) if SYNC_KEYWORDS.contains(k)) {
                return;
            }
            self.bump();
        }
    }

    fn recover_top(&mut self) {
        loop {
            if self.at_eof() {
                return;
            }
            if matches!(self.kind(), Some(TokenKind::Kw(k)) if SYNC_KEYWORDS.contains(k)) {
                return;
            }
            self.bump();
        }
    }

    fn end_stmt(&mut self) {
        if self.eat_nl_or_close() {
            return;
        }
        self.diag_here("স্টেটমেন্ট শেষে নতুন লাইন প্রত্যাশিত".to_string());
        self.recover_stmt();
    }

    fn eat_nl_or_close(&mut self) -> bool {
        if self.at_nl() {
            self.bump();
            true
        } else if self.at_op(";") {
            self.bump();
            true
        } else if self.at_op(",") {
            self.bump();
            true
        } else {
            self.at_eof() || self.at_op("}")
        }
    }

    fn parse_program(&mut self) -> Program {
        let mut prog = Program {
            imports: Vec::new(),
            structs: Vec::new(),
            enums: Vec::new(),
            funcs: Vec::new(),
            externs: Vec::new(),
            consts: Vec::new(),
            app: None,
        };
        self.skip_nl();
        while !self.at_eof() {
            // Where the cursor stood at the top of this iteration. Nothing
            // below promises to move it: `recover_top` deliberately stops *on*
            // a `SYNC_KEYWORDS` token without consuming it, and the rejection
            // branch at the bottom of this chain is entered with the offending
            // token already sitting there whenever that token is one of those
            // keywords but not one of the declarations handled above — `ধরি` is
            // exactly that case. The loop then re-entered at the same token,
            // pushed one more diagnostic, and did it again, forever: the
            // process grew `diags` until the machine ran out of memory. Seen
            // both directly (`ধরি x = ৫` at top level) and after any earlier
            // desync that left a `ধরি` line as the next top-level token.
            let before = self.p;
            if self.at_kw("ইম্পোর্ট") {
                self.bump();
                if let Some(id) = self.expect_member_name("'ইম্পোর্ট'-এর পরে মডিউলের নাম")
                {
                    prog.imports.push(id);
                }
                self.end_stmt();
                self.skip_nl();
            } else if self.at_kw("অ্যাপ") {
                if prog.app.is_some() {
                    self.diag_here("একাধিক 'অ্যাপ' ডিক্লারেশন".to_string());
                }
                prog.app = Some(self.parse_app());
                self.skip_nl();
                if !self.at_eof() {
                    self.diag_here("'অ্যাপ'-এর পরে শুধু নতুন লাইন থাকতে পারে".to_string());
                    self.recover_top();
                    self.skip_nl();
                }
            } else if self.at_kw("তথ্য") {
                if let Some(s) = self.parse_struct_decl() {
                    prog.structs.push(s);
                }
                self.skip_nl();
            } else if self.at_kw("এনাম") {
                if let Some(e) = self.parse_enum_decl() {
                    prog.enums.push(e);
                }
                self.skip_nl();
            } else if self.at_kw("ফাংশন") {
                let f = self.parse_fn();
                prog.funcs.push(Rc::new(f));
                self.skip_nl();
            } else if self.at_kw("এক্সটার্ন") {
                if let Some(eb) = self.parse_extern_block() {
                    prog.externs.push(eb);
                }
                self.skip_nl();
            } else if self.at_kw("ধ্রুবক") {
                self.bump();
                if let Some(c) = self.parse_const_tail() {
                    prog.consts.push(c);
                }
                self.end_stmt();
                self.skip_nl();
            } else {
                self.diag_here(
                    "শীর্ষ-স্তরে শুধু 'ইম্পোর্ট', 'ফাংশন', 'ধ্রুবক' বা 'অ্যাপ' থাকতে পারে".to_string(),
                );
                self.recover_top();
                self.skip_nl();
            }
            // The invariant that keeps the loop above finite: an iteration that
            // reports a diagnostic must also give up the token it complained
            // about. Recovery is allowed to stop early, so this is a floor, not
            // a strategy — it only fires where the old code spun.
            if self.p == before && !self.at_eof() {
                self.bump();
            }
        }
        prog
    }

    fn parse_app(&mut self) -> AppDecl {
        self.bump();
        let name = if matches!(self.kind(), Some(TokenKind::Ident(_))) {
            self.expect_ident("'অ্যাপ'-এর নাম")
        } else {
            None
        };
        let body = self.parse_app_block();
        AppDecl { name, body }
    }

    fn parse_app_block(&mut self) -> Block {
        let mut stmts = Vec::new();
        if !self.expect_op("{") {
            return Block { stmts };
        }
        loop {
            self.skip_nl();
            if self.at_op("}") {
                self.bump();
                break;
            }
            if self.at_eof() {
                self.diag_here("ব্লক বন্ধ হয়নি — '}' পাওয়া যায়নি".to_string());
                break;
            }
            if self.at_kw("ডিসপ্লে") {
                self.bump();
                self.display_depth += 1;
                let blk = self.parse_block();
                self.display_depth -= 1;
                stmts.push(Stmt::Display(blk));
                continue;
            }
            let s = self.parse_stmt();
            stmts.push(s);
        }
        Block { stmts }
    }

    /// Optional `<T, ...>` right after a `তথ্য`/`এনাম`/`ফাংশন` name — empty
    /// `Vec` (not an error) when there is no `<` at all, since generics are
    /// opt-in.
    fn parse_type_params(&mut self) -> Vec<Ident> {
        let mut params = Vec::new();
        if !self.eat_op("<") {
            return params;
        }
        if !self.at_op(">") {
            loop {
                match self.expect_ident("টাইপ-প্যারামিটারের নাম")
                {
                    Some(p) => params.push(p),
                    None => break,
                }
                if !self.eat_op(",") {
                    break;
                }
            }
        }
        self.expect_op(">");
        params
    }

    fn parse_struct_decl(&mut self) -> Option<StructDecl> {
        self.bump();
        let name = self.expect_ident("'তথ্য'-এর পরে নাম")?;
        let type_params = self.parse_type_params();
        if !self.expect_op("{") {
            return None;
        }
        let mut fields = Vec::new();
        loop {
            self.skip_nl();
            if self.at_op("}") {
                self.bump();
                break;
            }
            if self.at_eof() {
                self.diag_here("তথ্য বন্ধ হয়নি — '}' পাওয়া যায়নি".to_string());
                break;
            }
            let fname = self.expect_member_name("ফিল্ডের নাম")?;
            if !self.eat_op(":") {
                self.diag_here("':' প্রত্যাশিত — ফিল্ড টাইপ আবশ্যক".to_string());
                return None;
            }
            let fty = self.parse_type();
            fields.push((fname, fty));
            // Allow comma or newline as separator
            let mut has_separator = false;
            if self.eat_op(",") {
                has_separator = true;
            } else {
                self.skip_nl();
                if self.at_op("}") {
                    self.bump();
                    break;
                } else {
                    has_separator = true;
                }
            }
            if !has_separator && !self.at_op("}") {
                // Continue loop
            }
        }
        Some(StructDecl {
            name,
            type_params,
            fields,
        })
    }

    fn parse_enum_decl(&mut self) -> Option<EnumDecl> {
        self.bump();
        let name = self.expect_ident("'এনাম'-এর পরে নাম")?;
        let type_params = self.parse_type_params();
        if !self.expect_op("{") {
            return None;
        }
        let mut variants = Vec::new();
        loop {
            self.skip_nl();
            if self.at_op("}") {
                self.bump();
                break;
            }
            if self.at_eof() {
                self.diag_here("এনাম বন্ধ হয়নি — '}' পাওয়া যায়নি".to_string());
                break;
            }
            let vname = self.expect_variant_name()?;
            let mut payload = Vec::new();
            if self.eat_op("(") {
                if !self.at_op(")") {
                    loop {
                        payload.push(self.parse_type());
                        if !self.eat_op(",") {
                            break;
                        }
                    }
                }
                self.expect_op(")");
            }
            variants.push((vname, payload));
            // Allow comma or newline as separator
            let mut has_separator = false;
            if self.eat_op(",") {
                has_separator = true;
            } else {
                self.skip_nl();
                // If next is not }, we still continue (allow newline as separator)
                if self.at_op("}") {
                    self.bump();
                    break;
                } else {
                    has_separator = true;
                }
            }
            if !has_separator && !self.at_op("}") {
                // Continue loop
            }
        }
        Some(EnumDecl {
            name,
            type_params,
            variants,
        })
    }

    fn parse_fn(&mut self) -> FuncDecl {
        self.bump();
        let name = self
            .expect_ident("'ফাংশন'-এর পরে নাম")
            .unwrap_or_else(|| Ident {
                name: "ত্রুটি".to_string(),
                pos: self.pos(),
            });
        let type_params = self.parse_type_params();
        let mut params = Vec::new();
        if self.expect_op("(") {
            if !self.at_op(")") {
                loop {
                    // Support both typed (type name) and untyped (name) parameters
                    // Peek ahead: if after parsing a type, we see an identifier or keyword, it's typed
                    // If we see `)` or `,`, it's untyped (the "type" was actually the name)
                    let ty = self.parse_type();
                    let next_is_param_name = matches!(
                        self.kind(),
                        Some(TokenKind::Ident(_)) | Some(TokenKind::Kw(_))
                    );
                    let is_terminator = self.at_op(")") || self.at_op(",");
                    let pname = if next_is_param_name && !is_terminator {
                        // Typed parameter: consume the parameter name (Ident or keyword)
                        match self.kind().cloned() {
                            Some(TokenKind::Ident(name)) => {
                                self.bump();
                                Ident {
                                    name,
                                    pos: self.pos(),
                                }
                            }
                            Some(TokenKind::Kw(k)) => {
                                self.bump();
                                Ident {
                                    name: k.to_string(),
                                    pos: self.pos(),
                                }
                            }
                            _ => Ident {
                                name: "ত্রুটি".to_string(),
                                pos: self.pos(),
                            },
                        }
                    } else {
                        // Untyped parameter: the parsed "type" was actually the parameter name
                        let name_ident = match &ty {
                            TypeExpr::Named(id) => id.clone(),
                            _ => Ident {
                                name: "ত্রুটি".to_string(),
                                pos: self.pos(),
                            },
                        };
                        params.push(Param {
                            ty: TypeExpr::Named(Ident {
                                name: "অজানা".to_string(),
                                pos: name_ident.pos,
                            }),
                            name: name_ident,
                        });
                        if !self.eat_op(",") {
                            break;
                        }
                        continue;
                    };
                    params.push(Param { ty, name: pname });
                    if !self.eat_op(",") {
                        break;
                    }
                }
            }
            self.expect_op(")");
        }
        if !self.at_op("->") && !self.at_op("{") {
            self.diag_here("'->' প্রত্যাশিত — ফাংশনের রিটার্ন টাইপ আবশ্যক".to_string());
        }
        self.eat_op("->");
        let ret = self.parse_type();
        self.fn_depth += 1;
        let body = self.parse_block();
        self.fn_depth -= 1;
        FuncDecl {
            name,
            type_params,
            params,
            ret,
            body,
        }
    }

    /// `এক্সটার্ন "C" { ফাংশন name(টাইপ প্যারাম, ...) -> টাইপ ... }` — each
    /// entry is a signature only, no body (`{`/block never appears after
    /// the return type).
    fn parse_extern_block(&mut self) -> Option<ExternBlock> {
        let pos = self.pos();
        self.bump();
        let abi = match self.kind().cloned() {
            Some(TokenKind::Str(s)) => {
                self.bump();
                s
            }
            _ => {
                self.diag_here("'এক্সটার্ন'-এর পরে ABI-লেখা প্রত্যাশিত, যেমন \"C\"".to_string());
                String::new()
            }
        };
        if !self.expect_op("{") {
            return None;
        }
        let mut funcs = Vec::new();
        loop {
            self.skip_nl();
            if self.at_op("}") {
                self.bump();
                break;
            }
            if self.at_eof() {
                self.diag_here("'এক্সটার্ন' বন্ধ হয়নি — '}' পাওয়া যায়নি".to_string());
                break;
            }
            if !self.eat_kw("ফাংশন") {
                self.diag_here("'ফাংশন' প্রত্যাশিত".to_string());
                self.recover_stmt();
                continue;
            }
            let fname = self
                .expect_ident("'ফাংশন'-এর পরে নাম")
                .unwrap_or_else(|| Ident {
                    name: "ত্রুটি".to_string(),
                    pos: self.pos(),
                });
            let mut params = Vec::new();
            if self.expect_op("(") {
                if !self.at_op(")") {
                    loop {
                        let ty = self.parse_type();
                        let pname = self.expect_ident("প্যারামিটারের নাম").unwrap_or_else(|| Ident {
                            name: "ত্রুটি".to_string(),
                            pos: self.pos(),
                        });
                        params.push(Param { ty, name: pname });
                        if !self.eat_op(",") {
                            break;
                        }
                    }
                }
                self.expect_op(")");
            }
            if !self.at_op("->") {
                self.diag_here("'->' প্রত্যাশিত — এক্সটার্ন ফাংশনের রিটার্ন টাইপ আবশ্যক".to_string());
            }
            self.eat_op("->");
            let ret = self.parse_type();
            self.end_stmt();
            funcs.push(ExternFn {
                name: fname,
                params,
                ret,
            });
        }
        Some(ExternBlock { abi, pos, funcs })
    }

    fn parse_const_tail(&mut self) -> Option<ConstDecl> {
        let name = self.expect_ident("'ধ্রুবক'-এর পরে নাম")?;
        if !self.eat_op(":") {
            self.diag_here("':' প্রত্যাশিত — ধ্রুবকে টাইপ অ্যানোটেশন আবশ্যক".to_string());
            while !self.eat_nl_or_close() && !self.at_eof() {
                self.bump();
            }
            return None;
        }
        let ty = self.parse_type();
        if !self.eat_op("=") {
            self.diag_here("'=' প্রত্যাশিত".to_string());
            while !self.eat_nl_or_close() && !self.at_eof() {
                self.bump();
            }
            return None;
        }
        let init = self.parse_expr();
        Some(ConstDecl { name, ty, init })
    }

    fn parse_block(&mut self) -> Block {
        let mut stmts = Vec::new();
        if !self.expect_op("{") {
            return Block { stmts };
        }
        loop {
            self.skip_nl();
            if self.at_op("}") {
                self.bump();
                break;
            }
            if self.at_eof() {
                self.diag_here("ব্লক বন্ধ হয়নি — '}' পাওয়া যায়নি".to_string());
                break;
            }
            let s = self.parse_stmt();
            stmts.push(s);
        }
        Block { stmts }
    }

    fn parse_stmt(&mut self) -> Stmt {
        let out = self.parse_stmt_inner();
        out
    }

    fn parse_stmt_inner(&mut self) -> Stmt {
        if self.at_kw("ধরি") {
            self.bump();
            let name = match self.expect_ident("'ধরি'-এর পরে ভ্যারিয়েবলের নাম")
            {
                Some(n) => n,
                None => {
                    self.recover_stmt();
                    return Stmt::Nested(Block { stmts: vec![] });
                }
            };
            let ty = if self.eat_op(":") {
                Some(self.parse_type())
            } else {
                None
            };
            if !self.eat_op("=") {
                self.diag_here("'=' প্রত্যাশিত — 'ধরি'-তে ইনিশিয়ালাইজার আবশ্যক".to_string());
                self.recover_stmt();
                return Stmt::Nested(Block { stmts: vec![] });
            }
            let init = self.parse_expr();
            self.end_stmt();
            return Stmt::Var(VarDecl { name, ty, init });
        }
        if self.at_kw("ধ্রুবক") {
            self.bump();
            match self.parse_const_tail() {
                Some(c) => {
                    self.end_stmt();
                    Stmt::Const(c)
                }
                None => Stmt::Nested(Block { stmts: vec![] }),
            }
        } else if self.at_kw("যদি") {
            let s = self.parse_if();
            Stmt::If(s)
        } else if self.at_kw("লুপ") {
            let pos = self.pos();
            self.bump();
            self.expect_op("(");
            let count = self.parse_expr();
            self.expect_op(")");
            self.loop_depth += 1;
            let body = self.parse_block();
            self.loop_depth -= 1;
            self.end_stmt();
            Stmt::Loop(LoopStmt { pos, count, body })
        } else if self.at_kw("যতক্ষণ") {
            let pos = self.pos();
            self.bump();
            self.expect_op("(");
            let cond = self.parse_expr();
            self.expect_op(")");
            self.loop_depth += 1;
            let body = self.parse_block();
            self.loop_depth -= 1;
            self.end_stmt();
            Stmt::While(WhileStmt { pos, cond, body })
        } else if self.at_kw("প্রতি") {
            let pos = self.pos();
            self.bump();
            self.expect_op("(");
            // Support tuple pattern: ((a, b) : iter) or single ident (x : iter)
            let var = self.parse_pattern();
            if !self.eat_op(":") {
                self.diag_here("':' প্রত্যাশিত — 'প্রতি (ভ্যারিয়েবল : তালিকা)'".to_string());
            }
            let iter = self.parse_expr();
            self.expect_op(")");
            self.loop_depth += 1;
            let body = self.parse_block();
            self.loop_depth -= 1;
            self.end_stmt();
            Stmt::ForEach(ForEachStmt {
                pos,
                var,
                iter,
                body,
            })
        } else if self.at_kw("রিটার্ন") {
            let pos = self.pos();
            if self.fn_depth == 0 {
                self.diag_here("'রিটার্ন' শুধু ফাংশনের ভেতরে বৈধ".to_string());
            }
            self.bump();
            let value = if self.starts_expr() {
                Some(self.parse_expr())
            } else {
                None
            };
            self.end_stmt();
            Stmt::Return(ReturnStmt { pos, value })
        } else if self.at_kw("বিরতি") {
            let pos = self.pos();
            if self.loop_depth == 0 {
                self.diag_here("'বিরতি' শুধু লুপের ভেতরে বৈধ".to_string());
            }
            self.bump();
            self.end_stmt();
            Stmt::Break(pos)
        } else if self.at_kw("চলবে") {
            let pos = self.pos();
            if self.loop_depth == 0 {
                self.diag_here("'চলবে' শুধু লুপের ভেতরে বৈধ".to_string());
            }
            self.bump();
            self.end_stmt();
            Stmt::Continue(pos)
        } else if self.at_kw("চেষ্টা") {
            self.bump();
            let body = self.parse_block();
            if !self.eat_kw("ধরো") {
                self.diag_here("'চেষ্টা'-এর পরে 'ধরো' আবশ্যক".to_string());
                return Stmt::Nested(Block { stmts: vec![] });
            }
            self.expect_op("(");
            let err_var = match self.expect_ident("ত্রুটি ভ্যারিয়েবলের নাম")
            {
                Some(n) => n,
                None => return Stmt::Nested(Block { stmts: vec![] }),
            };
            self.expect_op(")");
            let handler = self.parse_block();
            self.end_stmt();
            return Stmt::TryCatch(TryCatchStmt {
                body,
                err_var,
                handler,
            });
        } else if self.at_kw("মিলাও") {
            let ms = self.parse_match_stmt();
            self.end_stmt();
            return Stmt::Match(ms);
        } else if self.at_op("{") {
            Stmt::Nested(self.parse_block())
        } else if let Some(TokenKind::Ident(name)) = self.kind().cloned() {
            // Widget names are contextual, not reserved: `কলাম(...)` builds a
            // column only inside a `ডিসপ্লে` block. Anywhere else — and in
            // any program with no UI at all — it is an ordinary identifier,
            // so a struct field or variable may be called `কলাম`.
            if self.display_depth > 0 && WIDGETS.contains(&name.as_str()) {
                let w = self.parse_widget(&name);
                return Stmt::Widget(w);
            }
            let e = self.parse_expr();
            self.end_stmt();
            Stmt::Expr(e)
        } else {
            let e = self.parse_expr();
            self.end_stmt();
            Stmt::Expr(e)
        }
    }

    fn parse_widget(&mut self, kw: &str) -> WidgetNode {
        let pos = self.pos();
        self.bump();
        let mut args = Vec::new();
        if self.expect_op("(") {
            if !self.at_op(")") {
                loop {
                    args.push(self.parse_expr());
                    if !self.eat_op(",") {
                        break;
                    }
                }
            }
            self.expect_op(")");
        }
        let body = if CONTAINER_WIDGETS.contains(&kw) {
            Some(self.parse_block())
        } else {
            None
        };
        self.end_stmt();
        WidgetNode {
            kw: kw.to_string(),
            pos,
            args,
            body,
        }
    }

    /// Entry point for a `যদি` statement — the only place that should ever
    /// consume the trailing end-of-statement (newline or `}`/EOF). See
    /// `parse_if_head` for why that has to live here and not there.
    fn parse_if(&mut self) -> IfStmt {
        let s = self.parse_if_head();
        self.end_stmt();
        s
    }

    /// Parses `যদি (cond) { .. } [নাহলে যদি ... | নাহলে { .. }]` *without*
    /// consuming the statement-ending newline. A `নাহলে যদি` chain is a
    /// right-recursive structure — each link is itself a full `IfStmt` — so
    /// this recurses into itself for every `elif`. If `end_stmt` were called
    /// here too (as it originally was, when this and `parse_if` were one
    /// function), every recursion level would consume it once, but the
    /// source only has one newline after the whole chain. The chain's
    /// innermost link would eat the real newline; every level above it
    /// would then find whatever follows the chain sitting where a newline
    /// was expected and report a bogus "স্টেটমেন্ট শেষে নতুন লাইন প্রত্যাশিত" —
    /// which stayed invisible for as long as every `নাহলে যদি` chain in the
    /// test suite happened to be the last statement in its block, since a
    /// stray `end_stmt` call right before a `}` is harmless. `parse_if`
    /// above is the one caller allowed to consume it, exactly once,
    /// regardless of how many links the chain has.
    fn parse_if_head(&mut self) -> IfStmt {
        let pos = self.pos();
        self.bump();
        self.expect_op("(");
        let cond = self.parse_expr();
        self.expect_op(")");
        let then = self.parse_block();
        let els = if self.eat_kw("নাহলে") {
            if self.at_kw("যদি") {
                Some(ElseBranch::If(Box::new(self.parse_if_head())))
            } else if self.at_op("{") {
                Some(ElseBranch::Block(self.parse_block()))
            } else {
                self.diag_here("'নাহলে'-এর পরে 'যদি' বা '{' প্রত্যাশিত".to_string());
                None
            }
        } else {
            None
        };
        IfStmt {
            pos,
            cond,
            then,
            els,
        }
    }

    fn starts_expr(&self) -> bool {
        match self.kind() {
            Some(TokenKind::Ident(_))
            | Some(TokenKind::Num(_))
            | Some(TokenKind::Str(_))
            | Some(TokenKind::Chr(_)) => true,
            Some(TokenKind::Kw(k)) => matches!(*k, "সত্য" | "মিথ্যা" | "ফাঁকা" | "না" | "মিলাও"),
            Some(TokenKind::Op(o)) => matches!(*o, "(" | "[" | "{" | "-"),
            _ => false,
        }
    }

    fn parse_expr(&mut self) -> Expr {
        self.parse_assign()
    }

    fn parse_assign(&mut self) -> Expr {
        // Parse the full expression first (including binary operators)
        let lhs = self.parse_or();
        if self.at_op("=") {
            let pos = lhs.pos;
            self.bump();
            let rhs = self.parse_assign();
            return Expr {
                kind: ExprKind::Assign(
                    Box::new(LValue {
                        base: Box::new(lhs),
                    }),
                    Box::new(rhs),
                ),
                pos,
            };
        }
        // Handle compound assignment operators (+=, -=, *, /=)
        for (op_str, bin_op) in [
            ("+=", BinOp::Add),
            ("-=", BinOp::Sub),
            ("*=", BinOp::Mul),
            ("/=", BinOp::Div),
        ] {
            if self.at_op(op_str) {
                let pos = lhs.pos;
                self.bump();
                let rhs = self.parse_assign();
                // desugar: x += rhs → x = x + rhs
                let combined = Expr {
                    kind: ExprKind::Binary(bin_op, Box::new(lhs.clone()), Box::new(rhs)),
                    pos,
                };
                return Expr {
                    kind: ExprKind::Assign(
                        Box::new(LValue {
                            base: Box::new(lhs),
                        }),
                        Box::new(combined),
                    ),
                    pos,
                };
            }
        }
        lhs
    }

    fn binary_ladder(
        &mut self,
        lower: fn(&mut P) -> Expr,
        ops: &[(&'static str, BinOp)],
        kw_ops: &[(&'static str, BinOp)],
    ) -> Expr {
        let mut lhs = lower(self);
        loop {
            let mut found: Option<(BinOp, Pos)> = None;
            if let Some(TokenKind::Op(o)) = self.kind() {
                let o = *o;
                if let Some((_, bop)) = ops.iter().find(|(s, _)| *s == o) {
                    found = Some((*bop, self.pos()));
                }
            } else if let Some(TokenKind::Kw(k)) = self.kind() {
                let k = *k;
                if let Some((_, bop)) = kw_ops.iter().find(|(s, _)| *s == k) {
                    found = Some((*bop, self.pos()));
                }
            }
            match found {
                Some((bop, pos)) => {
                    self.bump();
                    let rhs = lower(self);
                    lhs = Expr {
                        kind: ExprKind::Binary(bop, Box::new(lhs), Box::new(rhs)),
                        pos,
                    };
                }
                None => break,
            }
        }
        lhs
    }

    fn parse_or(&mut self) -> Expr {
        self.binary_ladder(P::parse_and, &[], &[("অথবা", BinOp::Or), ("বা", BinOp::Or)])
    }

    fn parse_and(&mut self) -> Expr {
        self.binary_ladder(P::parse_eq, &[], &[("এবং", BinOp::And)])
    }

    fn parse_eq(&mut self) -> Expr {
        self.binary_ladder(P::parse_rel, &[("==", BinOp::Eq), ("!=", BinOp::Neq)], &[])
    }

    fn parse_rel(&mut self) -> Expr {
        self.binary_ladder(
            P::parse_add,
            &[
                ("<", BinOp::Lt),
                (">", BinOp::Gt),
                ("<=", BinOp::Le),
                (">=", BinOp::Ge),
            ],
            &[],
        )
    }

    fn parse_add(&mut self) -> Expr {
        self.binary_ladder(P::parse_mul, &[("+", BinOp::Add), ("-", BinOp::Sub)], &[])
    }

    fn parse_mul(&mut self) -> Expr {
        self.binary_ladder(
            P::parse_unary,
            &[("*", BinOp::Mul), ("/", BinOp::Div), ("%", BinOp::Mod)],
            &[],
        )
    }

    fn parse_unary(&mut self) -> Expr {
        if self.at_op("-") {
            let pos = self.pos();
            self.bump();
            let e = self.parse_unary();
            return Expr {
                kind: ExprKind::Unary(UnaryOp::Neg, Box::new(e)),
                pos,
            };
        }
        if self.at_kw("না") {
            let pos = self.pos();
            self.bump();
            let e = self.parse_unary();
            return Expr {
                kind: ExprKind::Unary(UnaryOp::Not, Box::new(e)),
                pos,
            };
        }
        self.parse_postfix()
    }

    /// Try to parse explicit type arguments `<T1, T2, ...>` at a call site.
    /// Returns `Some(args)` only if `<...>` is immediately followed by `(`
    /// (i.e. it really is `f<T>(args)`, not `a < b` comparison). On failure
    /// restores `self.p` so the caller can re-parse at a lower precedence.
    fn try_parse_call_type_args(&mut self) -> Option<Vec<TypeExpr>> {
        if !self.at_op("<") {
            return None;
        }
        let save_p = self.p;
        let save_diags = self.diags.len();
        self.bump(); // consume '<'
        let mut args = Vec::new();
        if !self.at_op(">") {
            loop {
                args.push(self.parse_type());
                if !self.eat_op(",") {
                    break;
                }
            }
        }
        if !self.eat_op(">") {
            self.p = save_p;
            self.diags.truncate(save_diags);
            return None;
        }
        if !self.at_op("(") {
            self.p = save_p;
            self.diags.truncate(save_diags);
            return None;
        }
        Some(args)
    }

    fn parse_postfix(&mut self) -> Expr {
        let base = self.parse_primary();
        let mut sfx = Vec::new();
        loop {
            // Explicit type arguments: `f<T1, T2>(args)` — only when `<...>`
            // is immediately followed by `(`, otherwise it's a comparison
            // operator that belongs at the relational level.
            if let Some(type_args) = self.try_parse_call_type_args() {
                let pos = self.pos();
                self.bump(); // consume '('
                let mut args = Vec::new();
                if !self.at_op(")") {
                    loop {
                        args.push(self.parse_expr());
                        if !self.eat_op(",") {
                            break;
                        }
                    }
                }
                self.expect_op(")");
                sfx.push(Suffix::Call(type_args, args, pos));
            } else if self.at_op("(") {
                let pos = self.pos();
                self.bump();
                let mut args = Vec::new();
                if !self.at_op(")") {
                    loop {
                        args.push(self.parse_expr());
                        if !self.eat_op(",") {
                            break;
                        }
                    }
                }
                self.expect_op(")");
                sfx.push(Suffix::Call(Vec::new(), args, pos));
            } else if self.at_op("[") {
                let pos = self.pos();
                self.bump();
                let ix = self.parse_expr();
                self.expect_op("]");
                sfx.push(Suffix::Index(Box::new(ix), pos));
            } else if self.at_op(".") {
                self.bump();
                // Check for numeric tuple index first (.০, .১, etc.)
                if let Some(TokenKind::Num(NumTok::Int(n))) = self.kind().cloned() {
                    self.bump();
                    sfx.push(Suffix::TupleIndex(n as u32, self.pos()));
                } else if let Some(id) = self.member_keyword() {
                    sfx.push(Suffix::Field(id));
                } else if let Some(TokenKind::Ident(fname)) = self.kind().cloned() {
                    let fpos = self.pos();
                    self.bump();
                    sfx.push(Suffix::Field(Ident {
                        name: fname,
                        pos: fpos,
                    }));
                } else {
                    self.diag_here(
                        "'.'-এর পরে ফিল্ডের নাম বা টাপল ইন্ডেক্স (০, ১, ...) প্রত্যাশিত".to_string(),
                    );
                    break;
                }
            } else {
                break;
            }
        }
        if sfx.is_empty() {
            base
        } else {
            let pos = base.pos;
            Expr {
                kind: ExprKind::Postfix(Box::new(base), sfx),
                pos,
            }
        }
    }

    fn parse_primary(&mut self) -> Expr {
        let pos = self.pos();
        match self.kind().cloned() {
            Some(TokenKind::Num(NumTok::Int(v))) => {
                self.bump();
                self.lit(Lit::Int(v), pos)
            }
            Some(TokenKind::Num(NumTok::Float(v))) => {
                self.bump();
                self.lit(Lit::Float(v), pos)
            }
            Some(TokenKind::Str(s)) => {
                self.bump();
                self.lit(Lit::Str(s), pos)
            }
            Some(TokenKind::Chr(c)) => {
                self.bump();
                self.lit(Lit::Char(c), pos)
            }
            Some(TokenKind::Kw("সত্য")) => {
                self.bump();
                self.lit(Lit::Bool(true), pos)
            }
            Some(TokenKind::Kw("মিথ্যা")) => {
                self.bump();
                self.lit(Lit::Bool(false), pos)
            }
            Some(TokenKind::Kw("ফাঁকা")) => {
                self.bump();
                self.lit(Lit::Null, pos)
            }
            Some(TokenKind::Ident(name)) => {
                self.bump();
                if self.at_op(".")
                    && matches!(
                        self.t.get(self.p + 1).map(|t| &t.kind),
                        Some(TokenKind::Ident(_)) | Some(TokenKind::Kw(_))
                    )
                {
                    self.bump();
                    let member = match self.kind().cloned() {
                        Some(TokenKind::Ident(n)) => Some((n, self.pos())),
                        Some(TokenKind::Kw(k)) => Some((k.to_string(), self.pos())),
                        _ => None,
                    };
                    if let Some((name2, pos2)) = member {
                        self.bump();
                        return Expr {
                            kind: ExprKind::Qualified {
                                module: Ident { name, pos },
                                name: Ident {
                                    name: name2,
                                    pos: pos2,
                                },
                            },
                            pos,
                        };
                    }
                    self.diag_here("'.'-এর পরে নাম প্রত্যাশিত".to_string());
                    if !self.at_eof() {
                        self.bump();
                    }
                }
                Expr {
                    kind: ExprKind::Ident(Ident { name, pos }),
                    pos,
                }
            }
            // A primitive-type keyword in expression position is only ever
            // meaningful as a module qualifier — types are not values in
            // Kolom, so a bare `লেখা` can never be an expression on its own.
            // That makes `লেখা.বড়হাতের(...)` unambiguous, and lets the text
            // module share the name of the type it operates on.
            Some(TokenKind::Kw(k)) if PRIMITIVE_TYPES.contains(&k) => {
                self.bump();
                if self.at_op(".")
                    && matches!(
                        self.t.get(self.p + 1).map(|t| &t.kind),
                        Some(TokenKind::Ident(_)) | Some(TokenKind::Kw(_))
                    )
                {
                    self.bump();
                    let member = match self.kind().cloned() {
                        Some(TokenKind::Ident(n)) => Some((n, self.pos())),
                        Some(TokenKind::Kw(k2)) => Some((k2.to_string(), self.pos())),
                        _ => None,
                    };
                    if let Some((name2, pos2)) = member {
                        self.bump();
                        return Expr {
                            kind: ExprKind::Qualified {
                                module: Ident {
                                    name: k.to_string(),
                                    pos,
                                },
                                name: Ident {
                                    name: name2,
                                    pos: pos2,
                                },
                            },
                            pos,
                        };
                    }
                    self.diag_here("'.'-এর পরে নাম প্রত্যাশিত".to_string());
                    if !self.at_eof() {
                        self.bump();
                    }
                } else {
                    self.diag_here(format!("'{}' একটি টাইপের নাম — এখানে মান প্রত্যাশিত", k));
                }
                self.lit(Lit::Null, pos)
            }
            Some(TokenKind::Kw("মিলাও")) => self.parse_match_expr(),
            // Allow other keywords as identifiers in expression context
            Some(TokenKind::Kw(k)) => {
                self.bump();
                Expr {
                    kind: ExprKind::Ident(Ident {
                        name: k.to_string(),
                        pos,
                    }),
                    pos,
                }
            }
            Some(TokenKind::Op("{")) => Expr {
                kind: ExprKind::Nested(self.parse_block()),
                pos,
            },
            Some(TokenKind::Op("(")) => {
                self.bump();
                // Check for tuple literal: (e1, e2, ...) or (e1,)
                if self.at_op(")") {
                    // Empty tuple not allowed
                    self.diag_here("খালি টাপল অনুমোদিত নয়".to_string());
                    self.expect_op(")");
                    self.lit(Lit::Null, pos)
                } else {
                    let first = self.parse_expr();
                    if self.eat_op(",") {
                        // Tuple literal with at least two elements
                        let mut items = vec![first];
                        if !self.at_op(")") {
                            loop {
                                items.push(self.parse_expr());
                                if !self.eat_op(",") {
                                    break;
                                }
                            }
                        }
                        self.expect_op(")");
                        Expr {
                            kind: ExprKind::Tuple(items),
                            pos,
                        }
                    } else {
                        // Single expression in parentheses (grouping)
                        self.expect_op(")");
                        first
                    }
                }
            }
            Some(TokenKind::Op("[")) => {
                self.bump();
                let mut items = Vec::new();
                if !self.at_op("]") {
                    loop {
                        items.push(self.parse_expr());
                        if !self.eat_op(",") {
                            break;
                        }
                    }
                }
                self.expect_op("]");
                self.lit(Lit::Array(items), pos)
            }
            _ => {
                self.diag_here("এক্সপ্রেশন প্রত্যাশিত".to_string());
                if !self.at_eof() {
                    self.bump();
                }
                self.lit(Lit::Null, pos)
            }
        }
    }

    fn parse_match_expr(&mut self) -> Expr {
        let pos = self.pos();
        self.bump();
        let scrutinee = Box::new(self.parse_expr());
        if !self.expect_op("{") {
            return Expr {
                kind: ExprKind::Match(MatchExpr {
                    pos,
                    scrutinee,
                    arms: Vec::new(),
                }),
                pos,
            };
        }
        let mut arms = Vec::new();
        loop {
            self.skip_nl();
            if self.at_op("}") {
                self.bump();
                break;
            }
            if self.at_eof() {
                self.diag_here("'মিলাও' বন্ধ হয়নি — '}' পাওয়া যায়নি".to_string());
                break;
            }
            let pattern = self.parse_pattern();
            if !self.expect_op("=>") {
                break;
            }
            let body = if self.at_op("{") {
                let body_pos = self.pos();
                Expr {
                    kind: ExprKind::Nested(self.parse_block()),
                    pos: body_pos,
                }
            } else {
                self.parse_expr()
            };
            arms.push(MatchArm { pattern, body });
            if !self.eat_op(",") {
                self.skip_nl();
                if self.at_op("}") {
                    self.bump();
                    break;
                }
            }
        }
        Expr {
            kind: ExprKind::Match(MatchExpr {
                pos,
                scrutinee,
                arms,
            }),
            pos,
        }
    }

    fn parse_match_stmt(&mut self) -> MatchStmt {
        let pos = self.pos();
        self.bump();
        let scrutinee = Box::new(self.parse_expr());
        if !self.expect_op("{") {
            return MatchStmt {
                pos,
                scrutinee,
                arms: Vec::new(),
            };
        }
        let mut arms = Vec::new();
        loop {
            self.skip_nl();
            if self.at_op("}") {
                self.bump();
                break;
            }
            if self.at_eof() {
                self.diag_here("'মিলাও' বন্ধ হয়নি — '}' পাওয়া যায়নি".to_string());
                break;
            }
            let pattern = self.parse_pattern();
            if !self.expect_op("=>") {
                break;
            }
            let body = self.parse_arm_body();
            arms.push(MatchArmStmt { pattern, body });
            if !self.eat_op(",") {
                self.skip_nl();
                if self.at_op("}") {
                    self.bump();
                    break;
                }
            }
        }
        MatchStmt {
            pos,
            scrutinee,
            arms,
        }
    }

    /// Parse a match arm body — either a block `{ ... }` or a single statement.
    fn parse_arm_body(&mut self) -> Block {
        if self.at_op("{") {
            self.parse_block()
        } else {
            let stmt = self.parse_stmt();
            Block { stmts: vec![stmt] }
        }
    }

    fn parse_pattern(&mut self) -> Pattern {
        let pos = self.pos();
        // Check for tuple pattern first: (pattern, pattern, ...)
        if self.at_op("(") {
            self.bump();
            let mut patterns = Vec::new();
            if !self.at_op(")") {
                loop {
                    patterns.push(self.parse_pattern());
                    if !self.eat_op(",") {
                        break;
                    }
                }
            }
            self.expect_op(")");
            return Pattern::Tuple(patterns, pos);
        }
        // Check for literal patterns (string, number)
        if let Some(lit) = self.parse_literal_pattern() {
            return Pattern::Literal(lit, pos);
        }
        // Check for qualified pattern: module.Variant(payload)
        if let Some(TokenKind::Ident(mod_name)) = self.kind().cloned() {
            if self
                .t
                .get(self.p + 1)
                .map(|t| matches!(t.kind, TokenKind::Op(".")))
                == Some(true)
            {
                // Qualified pattern: module.Variant
                self.bump(); // consume module name
                self.bump(); // consume '.'
                let variant_name = match self.kind().cloned() {
                    Some(TokenKind::Ident(name)) => {
                        self.bump();
                        name
                    }
                    Some(TokenKind::Kw(name)) => {
                        self.bump();
                        name.to_string()
                    }
                    _ => {
                        self.diag_here("প্যাটার্নে ভ্যারিয়েন্টের নাম প্রত্যাশিত".to_string());
                        if !self.at_eof() {
                            self.bump();
                        }
                        return Pattern::Wildcard(pos);
                    }
                };
                let mut binds = Vec::new();
                if self.eat_op("(") {
                    if !self.at_op(")") {
                        loop {
                            if self.at_kw("_")
                                || (matches!(self.kind(), Some(TokenKind::Ident(n)) if n == "_"))
                            {
                                let _pos = self.pos();
                                self.bump();
                                binds.push(Ident {
                                    name: "_".to_string(),
                                    pos: _pos,
                                });
                            } else {
                                match self.expect_ident("প্যাটার্নে বাইন্ডিং নাম")
                                {
                                    Some(b) => binds.push(b),
                                    None => break,
                                }
                            }
                            if !self.eat_op(",") {
                                break;
                            }
                        }
                    }
                    self.expect_op(")");
                }
                return Pattern::Qualified {
                    module: Ident {
                        name: mod_name,
                        pos,
                    },
                    variant: Ident {
                        name: variant_name,
                        pos,
                    },
                    binds,
                    pos,
                };
            }
        }
        let variant_name = match self.kind().cloned() {
            Some(TokenKind::Ident(name)) if name == "_" => {
                self.bump();
                return Pattern::Wildcard(pos);
            }
            Some(TokenKind::Ident(name)) => {
                self.bump();
                name
            }
            Some(TokenKind::Kw(name)) => {
                self.bump();
                name.to_string()
            }
            _ => {
                self.diag_here("প্যাটার্ন প্রত্যাশিত — ভ্যারিয়েন্টের নাম, '_', বা '('".to_string());
                if !self.at_eof() {
                    self.bump();
                }
                return Pattern::Wildcard(pos);
            }
        };
        let mut binds = Vec::new();
        if self.eat_op("(") {
            if !self.at_op(")") {
                loop {
                    if self.at_kw("_")
                        || (matches!(self.kind(), Some(TokenKind::Ident(n)) if n == "_"))
                    {
                        let _pos = self.pos();
                        self.bump();
                        binds.push(Ident {
                            name: "_".to_string(),
                            pos: _pos,
                        });
                    } else {
                        match self.expect_ident("প্যাটার্নে বাইন্ডিং নাম")
                        {
                            Some(b) => binds.push(b),
                            None => break,
                        }
                    }
                    if !self.eat_op(",") {
                        break;
                    }
                }
            }
            self.expect_op(")");
        }
        Pattern::Variant {
            name: Ident {
                name: variant_name,
                pos,
            },
            binds,
            pos,
        }
    }

    fn parse_literal_pattern(&mut self) -> Option<Lit> {
        match self.kind().cloned() {
            Some(TokenKind::Str(s)) => {
                let lit = Lit::Str(s);
                self.bump();
                Some(lit)
            }
            Some(TokenKind::Num(NumTok::Int(n))) => {
                let lit = Lit::Int(n);
                self.bump();
                Some(lit)
            }
            Some(TokenKind::Num(NumTok::Float(f))) => {
                let lit = Lit::Float(f);
                self.bump();
                Some(lit)
            }
            Some(TokenKind::Kw("সত্য")) => {
                self.bump();
                Some(Lit::Bool(true))
            }
            Some(TokenKind::Kw("মিথ্যা")) => {
                self.bump();
                Some(Lit::Bool(false))
            }
            _ => None,
        }
    }

    fn lit(&mut self, l: Lit, pos: Pos) -> Expr {
        Expr {
            kind: ExprKind::Lit(l),
            pos,
        }
    }

    fn parse_type(&mut self) -> TypeExpr {
        let base = if self.at_kw("শেয়ার") {
            self.bump();
            TypeExpr::Shared(Box::new(self.parse_type_base()))
        } else {
            self.parse_type_base()
        };
        let mut ty = base;
        while self.at_op("[") {
            if matches!(
                self.t.get(self.p + 1).map(|t| &t.kind),
                Some(TokenKind::Op("]"))
            ) {
                self.bump();
                self.bump();
                ty = TypeExpr::Array(Box::new(ty));
            } else {
                break;
            }
        }
        ty
    }

    fn parse_type_base(&mut self) -> TypeExpr {
        let pos = self.pos();
        match self.kind().cloned() {
            Some(TokenKind::Op("(")) => {
                self.bump();
                let mut params = Vec::new();
                if !self.at_op(")") {
                    loop {
                        params.push(self.parse_type());
                        if !self.eat_op(",") {
                            break;
                        }
                    }
                }
                self.expect_op(")");
                if self.at_op("->") {
                    self.bump();
                    let ret = self.parse_type();
                    TypeExpr::Func(params, Box::new(ret))
                } else {
                    TypeExpr::Tuple(params)
                }
            }
            Some(TokenKind::Kw(k)) if k == "ম্যাপ" => {
                self.bump();
                let use_angle = self.eat_op("<");
                let use_square = if !use_angle { self.eat_op("[") } else { false };
                if !use_angle && !use_square {
                    return TypeExpr::Named(Ident {
                        name: "ম্যাপ".into(),
                        pos,
                    });
                }
                let key_ty = self.parse_type();
                if !self.expect_op(",") {
                    return TypeExpr::Named(Ident {
                        name: "ম্যাপ".into(),
                        pos,
                    });
                }
                let val_ty = self.parse_type();
                if use_angle {
                    self.expect_op(">");
                } else {
                    self.expect_op("]");
                }
                TypeExpr::Map(Box::new(key_ty), Box::new(val_ty))
            }
            Some(TokenKind::Kw(k)) if PRIMITIVE_TYPES.contains(&k) => {
                self.bump();
                TypeExpr::Named(Ident {
                    name: k.to_string(),
                    pos,
                })
            }
            Some(TokenKind::Kw(k)) => {
                // Allow any keyword as a type name (custom types can shadow keywords)
                self.bump();
                TypeExpr::Named(Ident {
                    name: k.to_string(),
                    pos,
                })
            }
            Some(TokenKind::Ident(name)) => {
                self.bump();
                // Check for qualified type name: module.TypeName
                if self.eat_op(".") {
                    if let Some(TokenKind::Ident(name2)) = self.kind().cloned() {
                        self.bump();
                        if self.at_op("<") {
                            self.bump();
                            let mut args = Vec::new();
                            if !self.at_op(">") {
                                loop {
                                    args.push(self.parse_type());
                                    if !self.eat_op(",") {
                                        break;
                                    }
                                }
                            }
                            self.expect_op(">");
                            return TypeExpr::Generic(Ident { name: name2, pos }, args);
                        }
                        return TypeExpr::Qualified(
                            Ident { name, pos },
                            Ident { name: name2, pos },
                        );
                    }
                }
                if self.at_op("<") {
                    self.bump();
                    let mut args = Vec::new();
                    if !self.at_op(">") {
                        loop {
                            args.push(self.parse_type());
                            if !self.eat_op(",") {
                                break;
                            }
                        }
                    }
                    self.expect_op(">");
                    return TypeExpr::Generic(Ident { name, pos }, args);
                }
                TypeExpr::Named(Ident { name, pos })
            }
            _ => {
                self.diag_here("টাইপ প্রত্যাশিত".to_string());
                if !self.at_eof() {
                    self.bump();
                }
                TypeExpr::Named(Ident {
                    name: "ত্রুটি".into(),
                    pos,
                })
            }
        }
    }
}

pub fn parse(tokens: Vec<Token>) -> (Program, Vec<Diagnostic>) {
    if tokens.is_empty() {
        return (
            Program {
                imports: Vec::new(),
                structs: Vec::new(),
                enums: Vec::new(),
                funcs: Vec::new(),
                externs: Vec::new(),
                consts: Vec::new(),
                app: None,
            },
            Vec::new(),
        );
    }
    let mut p = P {
        t: tokens,
        p: 0,
        diags: Vec::new(),
        fn_depth: 0,
        loop_depth: 0,
        display_depth: 0,
    };
    let prog = p.parse_program();
    (prog, p.diags)
}

#[cfg(test)]
mod widget_name_tests {
    use super::{CONTAINER_WIDGETS, WIDGETS};

    /// The lexer normalizes identifiers to NFC, and `parse_stmt` picks widgets
    /// out by comparing that normalized text against these tables. An entry in
    /// any other form could never match, so a widget name typed the
    /// precomposed way (which several Bengali keyboards emit) would silently
    /// parse as an ordinary call instead. `kolom-lexer` asserts the same thing
    /// about `KEYWORDS`; these names left that table when they became
    /// contextual, so they need their own guard.
    #[test]
    fn widget_tables_are_nfc() {
        use unicode_normalization::UnicodeNormalization;
        for w in WIDGETS.iter().chain(CONTAINER_WIDGETS.iter()) {
            let nfc: String = w.nfc().collect();
            assert_eq!(nfc, **w, "widget name {w:?} is not NFC");
        }
    }

    /// Every container widget must also be a widget — otherwise it would take
    /// a block that `parse_stmt` never lets it reach.
    #[test]
    fn container_widgets_are_widgets() {
        for c in CONTAINER_WIDGETS {
            assert!(
                WIDGETS.contains(c),
                "container widget {c:?} missing from WIDGETS"
            );
        }
    }
}

#[cfg(test)]
mod top_level_recovery_tests {
    use super::parse;

    /// A top-level `ধরি` is rejected — the language allows only `ইম্পোর্ট`,
    /// `ফাংশন`, `ধ্রুবক` and `অ্যাপ` there — and rejecting it must also give up
    /// the offending token. `recover_top` stops *on* a `SYNC_KEYWORDS` token
    /// without consuming it, and this rejection branch is entered with `ধরি`
    /// already sitting on the cursor, so before the progress guard the loop
    /// re-ran at the same token forever, pushing one diagnostic per pass until
    /// the process had eaten the machine's memory. `kolom sema`, `kolom ast`
    /// and `kolom চালাও` all parse before they do anything else, so a single
    /// stray top-level `ধরি` hung every one of them.
    #[test]
    fn top_level_dhori_is_rejected_without_spinning() {
        let (tokens, lex_errors) = kolom_lexer::lex("ধরি x = ৫\nঅ্যাপ {\n    লেখো(\"ক\")\n}\n");
        assert!(
            lex_errors.is_empty(),
            "unexpected lex errors: {lex_errors:?}"
        );
        let (program, diags) = parse(tokens);
        assert!(
            diags.iter().any(|d| d.message.contains("শীর্ষ-স্তরে")),
            "a top-level 'ধরি' must be reported: {diags:?}"
        );
        // Recovery stops at `অ্যাপ` rather than swallowing the file, so the
        // declaration after the rejected statement still parses.
        assert!(program.app.is_some(), "the 'অ্যাপ' after the junk must parse");
    }

    /// A malformed generic type followed by a top-level `ধরি` must report the
    /// syntax error and still recover far enough to parse the later `অ্যাপ`.
    #[test]
    fn faka_in_expression_position_is_the_unit_literal() {
        let source = "ফাংশন নীরব() -> ফাঁকা {\n    রিটার্ন ফাঁকা\n}\nঅ্যাপ {\n    ধরি একক = ফাঁকা\n}\n";
        let (tokens, lex_errors) = kolom_lexer::lex(source);
        assert!(
            lex_errors.is_empty(),
            "unexpected lex errors: {lex_errors:?}"
        );
        let (program, diags) = parse(tokens);
        assert!(
            diags.is_empty(),
            "`রিটার্ন ফাঁকা` must parse as a value, not a type name: {diags:?}"
        );

        use crate::ast::{ExprKind, Lit, Stmt};
        let ret = match program.funcs[0].body.stmts.as_slice() {
            [Stmt::Return(r)] => r.value.as_ref().expect("return has a value"),
            other => panic!("expected a single return, got {other:?}"),
        };
        assert!(
            matches!(ret.kind, ExprKind::Lit(Lit::Null)),
            "return value must be the unit literal, got {:?}",
            ret.kind
        );
        let binding = program.app.expect("app");
        let init = match binding.body.stmts.as_slice() {
            [Stmt::Var(v)] => &v.init,
            other => panic!("expected a single let, got {other:?}"),
        };
        assert!(
            matches!(init.kind, ExprKind::Lit(Lit::Null)),
            "assigned value must be the unit literal, got {:?}",
            init.kind
        );
    }

    #[test]
    fn other_primitive_type_names_are_still_not_values() {
        let source = "অ্যাপ {\n    লেখো(সংখ্যা)\n}\n";
        let (tokens, lex_errors) = kolom_lexer::lex(source);
        assert!(lex_errors.is_empty(), "unexpected lex errors: {lex_errors:?}");
        let (_program, diags) = parse(tokens);
        assert!(
            diags
                .iter()
                .any(|d| d.message.contains("টাইপের নাম")),
            "bare `সংখ্যা` must still be rejected in expression position: {diags:?}"
        );
    }

    #[test]
    fn desync_before_a_top_level_dhori_still_terminates() {
        let source = "ফাংশন f(এস্ট.প্রোগ্রাম<লেখা prog) -> লেখা {\n    ধরি s = \"\"\n    রিটার্ন s\n}\nধরি orphan = ১\nঅ্যাপ {\n}\n";
        let (tokens, lex_errors) = kolom_lexer::lex(source);
        assert!(
            lex_errors.is_empty(),
            "unexpected lex errors: {lex_errors:?}"
        );
        let (program, diags) = parse(tokens);
        assert!(!diags.is_empty(), "the syntax errors must be reported");
        assert!(
            program.app.is_some(),
            "the 'অ্যাপ' after the malformed declarations must parse"
        );
    }
}
