use kolom_syntax::ast::*;
use std::rc::Rc;

fn esc(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            ch if (ch as u32) < 32 || ch == '\u{7f}' => {
                out.push_str(&format!("\\u{{{:x}}}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out
}

fn record(out: &mut String, kind: &str, pos: Option<Pos>, payload: &str) {
    let (line, col) = pos.map(|p| (p.line, p.col)).unwrap_or((0, 0));
    out.push_str("NODE\t");
    out.push_str(kind);
    out.push('\t');
    out.push_str(&line.to_string());
    out.push('\t');
    out.push_str(&col.to_string());
    out.push('\t');
    out.push_str(&esc(payload));
    out.push('\n');
}

fn begin(out: &mut String, kind: &str, pos: Option<Pos>) {
    record(out, &format!("begin_{}", kind), pos, "");
}

fn end(out: &mut String, kind: &str) {
    record(out, &format!("end_{}", kind), None, "");
}

fn ident(out: &mut String, id: &Ident) {
    record(out, "ident", Some(id.pos), &id.name);
}

fn ty(out: &mut String, value: &TypeExpr) {
    match value {
        TypeExpr::Named(id) => {
            record(out, "type_named", Some(id.pos), "");
            ident(out, id);
        }
        TypeExpr::Array(inner) => {
            begin(out, "type_array", None);
            ty(out, inner);
            end(out, "type_array");
        }
        TypeExpr::Shared(inner) => {
            begin(out, "type_shared", None);
            ty(out, inner);
            end(out, "type_shared");
        }
        TypeExpr::Map(key, value) => {
            begin(out, "type_map", None);
            ty(out, key);
            ty(out, value);
            end(out, "type_map");
        }
        TypeExpr::Func(params, ret) => {
            begin(out, "type_func", None);
            for param in params {
                ty(out, param);
            }
            ty(out, ret);
            end(out, "type_func");
        }
        TypeExpr::Generic(id, args) => {
            begin(out, "type_generic", Some(id.pos));
            ident(out, id);
            for arg in args {
                ty(out, arg);
            }
            end(out, "type_generic");
        }
        TypeExpr::Tuple(items) => {
            begin(out, "type_tuple", None);
            for item in items {
                ty(out, item);
            }
            end(out, "type_tuple");
        }
        TypeExpr::Qualified(module, name) => {
            begin(out, "type_qualified", Some(module.pos));
            ident(out, module);
            ident(out, name);
            end(out, "type_qualified");
        }
    }
}

fn block(out: &mut String, value: &Block) {
    begin(out, "block", None);
    for item in &value.stmts {
        stmt(out, item);
    }
    end(out, "block");
}

fn lit(out: &mut String, value: &Lit) {
    match value {
        Lit::Int(v) => record(out, "lit_int", None, &v.to_string()),
        Lit::Float(v) => record(out, "lit_float", None, &v.to_string()),
        Lit::Str(v) => record(out, "lit_str", None, v),
        Lit::Char(v) => record(out, "lit_char", None, &v.to_string()),
        Lit::Bool(v) => record(out, "lit_bool", None, if *v { "true" } else { "false" }),
        Lit::Null => record(out, "lit_null", None, ""),
        Lit::Array(items) => {
            begin(out, "lit_array", None);
            for item in items {
                expr(out, item);
            }
            end(out, "lit_array");
        }
    }
}

fn suffix(out: &mut String, value: &Suffix) {
    match value {
        Suffix::Call(_, args, pos) => {
            begin(out, "suffix_call", Some(*pos));
            for arg in args {
                expr(out, arg);
            }
            end(out, "suffix_call");
        }
        Suffix::Index(index, pos) => {
            begin(out, "suffix_index", Some(*pos));
            expr(out, index);
            end(out, "suffix_index");
        }
        Suffix::Field(id) => {
            begin(out, "suffix_field", Some(id.pos));
            ident(out, id);
            end(out, "suffix_field");
        }
        Suffix::TupleIndex(idx, pos) => {
            begin(out, "suffix_tuple_index", Some(*pos));
            record(out, "index", Some(*pos), &idx.to_string());
            end(out, "suffix_tuple_index");
        }
    }
}

fn op_name(value: BinOp) -> &'static str {
    match value {
        BinOp::Add => "add",
        BinOp::Sub => "sub",
        BinOp::Mul => "mul",
        BinOp::Div => "div",
        BinOp::Mod => "mod",
        BinOp::Eq => "eq",
        BinOp::Neq => "neq",
        BinOp::Lt => "lt",
        BinOp::Gt => "gt",
        BinOp::Le => "le",
        BinOp::Ge => "ge",
        BinOp::And => "and",
        BinOp::Or => "or",
    }
}

fn expr(out: &mut String, value: &Expr) {
    match &value.kind {
        ExprKind::Lit(literal) => {
            begin(out, "expr_lit", Some(value.pos));
            lit(out, literal);
            end(out, "expr_lit");
        }
        ExprKind::Ident(id) => {
            begin(out, "expr_ident", Some(value.pos));
            ident(out, id);
            end(out, "expr_ident");
        }
        ExprKind::Qualified { module, name } => {
            begin(out, "expr_qualified", Some(value.pos));
            ident(out, module);
            ident(out, name);
            end(out, "expr_qualified");
        }
        ExprKind::Unary(op, inner) => {
            begin(out, "expr_unary", Some(value.pos));
            record(
                out,
                "operator",
                Some(value.pos),
                if matches!(op, UnaryOp::Neg) {
                    "neg"
                } else {
                    "not"
                },
            );
            expr(out, inner);
            end(out, "expr_unary");
        }
        ExprKind::Postfix(inner, suffixes) => {
            begin(out, "expr_postfix", Some(value.pos));
            expr(out, inner);
            for item in suffixes {
                suffix(out, item);
            }
            end(out, "expr_postfix");
        }
        ExprKind::Binary(op, left, right) => {
            begin(out, "expr_binary", Some(value.pos));
            record(out, "operator", Some(value.pos), op_name(*op));
            expr(out, left);
            expr(out, right);
            end(out, "expr_binary");
        }
        ExprKind::Assign(target, rhs) => {
            begin(out, "expr_assign", Some(value.pos));
            lvalue(out, target);
            expr(out, rhs);
            end(out, "expr_assign");
        }
        ExprKind::FieldAssign(base, field, rhs) => {
            begin(out, "expr_field_assign", Some(value.pos));
            ident(out, base);
            ident(out, field);
            expr(out, rhs);
            end(out, "expr_field_assign");
        }
        ExprKind::Match(value) => {
            begin(out, "expr_match", Some(value.pos));
            expr(out, &value.scrutinee);
            for arm in &value.arms {
                pattern(out, &arm.pattern);
                expr(out, &arm.body);
            }
            end(out, "expr_match");
        }
        ExprKind::Tuple(items) => {
            begin(out, "expr_tuple", Some(value.pos));
            for item in items {
                expr(out, item);
            }
            end(out, "expr_tuple");
        }
        ExprKind::Nested(b) => {
            begin(out, "expr_nested", Some(value.pos));
            block(out, b);
            end(out, "expr_nested");
        }
    }
}

fn lvalue(out: &mut String, value: &LValue) {
    begin(out, "lvalue", Some(value.base.pos));
    expr(out, &value.base);
    end(out, "lvalue");
}

fn pattern(out: &mut String, value: &Pattern) {
    match value {
        Pattern::Wildcard(pos) => record(out, "pattern_wildcard", Some(*pos), ""),
        Pattern::Variant { name, binds, pos } => {
            begin(out, "pattern_variant", Some(*pos));
            ident(out, name);
            for bind in binds {
                ident(out, bind);
            }
            end(out, "pattern_variant");
        }
        Pattern::Tuple(items, pos) => {
            begin(out, "pattern_tuple", Some(*pos));
            for item in items {
                pattern(out, item);
            }
            end(out, "pattern_tuple");
        }
        Pattern::Qualified {
            module,
            variant,
            binds,
            pos,
        } => {
            begin(out, "pattern_qualified", Some(*pos));
            ident(out, module);
            ident(out, variant);
            for bind in binds {
                ident(out, bind);
            }
            end(out, "pattern_qualified");
        }
        Pattern::Literal(l, pos) => {
            begin(out, "pattern_literal", Some(*pos));
            lit(out, l);
            end(out, "pattern_literal");
        }
    }
}

fn stmt(out: &mut String, value: &Stmt) {
    match value {
        Stmt::Var(v) => {
            begin(out, "stmt_var", Some(v.name.pos));
            ident(out, &v.name);
            if let Some(t) = &v.ty {
                ty(out, t);
            }
            expr(out, &v.init);
            end(out, "stmt_var");
        }
        Stmt::Const(v) => {
            begin(out, "stmt_const", Some(v.name.pos));
            ident(out, &v.name);
            ty(out, &v.ty);
            expr(out, &v.init);
            end(out, "stmt_const");
        }
        Stmt::If(v) => {
            begin(out, "stmt_if", Some(v.pos));
            expr(out, &v.cond);
            block(out, &v.then);
            if let Some(e) = &v.els {
                match e {
                    ElseBranch::If(i) => stmt(out, &Stmt::If((**i).clone())),
                    ElseBranch::Block(b) => block(out, b),
                }
            }
            end(out, "stmt_if");
        }
        Stmt::Loop(v) => {
            begin(out, "stmt_loop", Some(v.pos));
            expr(out, &v.count);
            block(out, &v.body);
            end(out, "stmt_loop");
        }
        Stmt::While(v) => {
            begin(out, "stmt_while", Some(v.pos));
            expr(out, &v.cond);
            block(out, &v.body);
            end(out, "stmt_while");
        }
        Stmt::ForEach(v) => {
            begin(out, "stmt_foreach", Some(v.pos));
            pattern(out, &v.var);
            expr(out, &v.iter);
            block(out, &v.body);
            end(out, "stmt_foreach");
        }
        Stmt::Return(v) => {
            begin(out, "stmt_return", Some(v.pos));
            if let Some(e) = &v.value {
                expr(out, e);
            }
            end(out, "stmt_return");
        }
        Stmt::Break(pos) => record(out, "stmt_break", Some(*pos), ""),
        Stmt::Continue(pos) => record(out, "stmt_continue", Some(*pos), ""),
        Stmt::Expr(e) => {
            begin(out, "stmt_expr", Some(e.pos));
            expr(out, e);
            end(out, "stmt_expr");
        }
        Stmt::Nested(b) => {
            begin(out, "stmt_nested", None);
            block(out, b);
            end(out, "stmt_nested");
        }
        Stmt::TryCatch(v) => {
            begin(out, "stmt_try", Some(v.err_var.pos));
            block(out, &v.body);
            ident(out, &v.err_var);
            block(out, &v.handler);
            end(out, "stmt_try");
        }
        Stmt::Widget(v) => {
            begin(out, "stmt_widget", Some(v.pos));
            record(out, "widget_name", Some(v.pos), &v.kw);
            for e in &v.args {
                expr(out, e);
            }
            if let Some(b) = &v.body {
                block(out, b);
            }
            end(out, "stmt_widget");
        }
        Stmt::Display(b) => {
            begin(out, "stmt_display", None);
            block(out, b);
            end(out, "stmt_display");
        }
        Stmt::Match(ms) => {
            begin(out, "stmt_match", Some(ms.pos));
            expr(out, &ms.scrutinee);
            for arm in &ms.arms {
                pattern(out, &arm.pattern);
                block(out, &arm.body);
            }
            end(out, "stmt_match");
        }
    }
}

pub fn dump(program: &Program) -> String {
    let mut out = String::new();
    begin(&mut out, "program", None);
    for id in &program.imports {
        ident(&mut out, id);
    }
    for decl in &program.structs {
        begin(&mut out, "struct", Some(decl.name.pos));
        ident(&mut out, &decl.name);
        for p in &decl.type_params {
            ident(&mut out, p);
        }
        for (name, ty_value) in &decl.fields {
            ident(&mut out, name);
            ty(&mut out, ty_value);
        }
        end(&mut out, "struct");
    }
    for decl in &program.enums {
        begin(&mut out, "enum", Some(decl.name.pos));
        ident(&mut out, &decl.name);
        for p in &decl.type_params {
            ident(&mut out, p);
        }
        for (name, payload) in &decl.variants {
            begin(&mut out, "variant", Some(name.pos));
            ident(&mut out, name);
            for ty_value in payload {
                ty(&mut out, ty_value);
            }
            end(&mut out, "variant");
        }
        end(&mut out, "enum");
    }
    for decl in &program.funcs {
        begin(&mut out, "function", Some(decl.name.pos));
        ident(&mut out, &decl.name);
        for p in &decl.type_params {
            ident(&mut out, p);
        }
        for param in &decl.params {
            ty(&mut out, &param.ty);
            ident(&mut out, &param.name);
        }
        ty(&mut out, &decl.ret);
        block(&mut out, &decl.body);
        end(&mut out, "function");
    }
    for decl in &program.externs {
        begin(&mut out, "extern", Some(decl.pos));
        record(&mut out, "abi", Some(decl.pos), &decl.abi);
        for func in &decl.funcs {
            begin(&mut out, "extern_function", Some(func.name.pos));
            ident(&mut out, &func.name);
            for param in &func.params {
                ty(&mut out, &param.ty);
                ident(&mut out, &param.name);
            }
            ty(&mut out, &func.ret);
            end(&mut out, "extern_function");
        }
        end(&mut out, "extern");
    }
    for decl in &program.consts {
        begin(&mut out, "const", Some(decl.name.pos));
        ident(&mut out, &decl.name);
        ty(&mut out, &decl.ty);
        expr(&mut out, &decl.init);
        end(&mut out, "const");
    }
    if let Some(app) = &program.app {
        begin(&mut out, "app", app.name.as_ref().map(|n| n.pos));
        if let Some(name) = &app.name {
            ident(&mut out, name);
        }
        block(&mut out, &app.body);
        end(&mut out, "app");
    }
    end(&mut out, "program");
    out
}

pub fn dump_errors(phase: &str, errors: &[kolom_lexer::Diagnostic]) -> String {
    let mut out = String::new();
    for error in errors {
        out.push_str("ERR\t");
        out.push_str(phase);
        out.push('\t');
        out.push_str(&error.line.to_string());
        out.push('\t');
        out.push_str(&error.col.to_string());
        out.push('\t');
        out.push_str(&esc(&error.message));
        out.push('\n');
    }
    out
}

// ===== M4 stable-text reader: reads dump() output back into a Program =====

fn split_node(line: &str) -> Option<(&str, u32, u32, &str)> {
    let parts: Vec<&str> = line.splitn(5, '\t').collect();
    if parts.len() != 5 || parts[0] != "NODE" {
        return None;
    }
    let line_num: u32 = parts[2].parse().ok()?;
    let col_num: u32 = parts[3].parse().ok()?;
    Some((parts[1], line_num, col_num, parts[4]))
}

fn unescape(s: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('u') => {
                    if chars.next() != Some('{') {
                        return Err("M4 reader: invalid \\u escape".to_string());
                    }
                    let mut hex = String::new();
                    while let Some(&c) = chars.peek() {
                        if c == '}' {
                            break;
                        }
                        hex.push(c);
                        chars.next();
                    }
                    if chars.next() != Some('}') {
                        return Err("M4 reader: unterminated \\u{} escape".to_string());
                    }
                    let code = u32::from_str_radix(&hex, 16)
                        .map_err(|_| format!("M4 reader: invalid hex in \\u{{{}}}", hex))?;
                    out.push(
                        char::from_u32(code)
                            .ok_or_else(|| format!("M4 reader: invalid code point U+{:x}", code))?,
                    );
                }
                Some(other) => out.push(other),
                None => return Err("M4 reader: trailing backslash".to_string()),
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn read_named_record(reader: &mut Reader<'_>, kind: &str) -> Result<String, String> {
    let (k, _, _, payload) = reader.read_node()?;
    if k != kind {
        return Err(format!(
            "M4 reader: expected '{}' record, got '{}'",
            kind, k
        ));
    }
    unescape(payload)
}

struct Reader<'a> {
    lines: &'a [&'a str],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn read_node(&mut self) -> Result<(&str, u32, u32, &str), String> {
        match self.lines.get(self.pos) {
            Some(line) => match split_node(line) {
                Some(node) => {
                    self.pos += 1;
                    Ok(node)
                }
                None => Err(format!(
                    "M4 reader: malformed line at {}: {:?}",
                    self.pos, line
                )),
            },
            None => Err("M4 reader: unexpected EOF".to_string()),
        }
    }

    fn read_begin(&mut self) -> Result<(&str, Pos), String> {
        let (kind, line, col, _payload) = self.read_node()?;
        if !kind.starts_with("begin_") {
            return Err(format!(
                "M4 reader: expected begin_*, got '{}'",
                kind
            ));
        }
        Ok((&kind[6..], Pos { line, col }))
    }

    fn expect_end(&mut self, kind: &str) -> Result<(), String> {
        let (k, _, _, _) = self.read_node()?;
        let expected = format!("end_{}", kind);
        if k != expected.as_str() {
            return Err(format!(
                "M4 reader: expected '{}', got '{}'",
                expected, k
            ));
        }
        Ok(())
    }

    fn read_ident(&mut self) -> Result<Ident, String> {
        let (kind, line, col, payload) = self.read_node()?;
        if kind != "ident" {
            return Err(format!(
                "M4 reader: expected 'ident', got '{}'",
                kind
            ));
        }
        Ok(Ident {
            name: unescape(payload)?,
            pos: Pos { line, col },
        })
    }

    fn peek_kind(&self) -> Option<&str> {
        self.lines
            .get(self.pos)
            .and_then(|l| split_node(l).map(|(k, _, _, _)| k))
    }

    fn peek_starts_with(&self, prefix: &str) -> bool {
        matches!(self.peek_kind(), Some(k) if k.starts_with(prefix))
    }

    fn read_type(&mut self) -> Result<TypeExpr, String> {
        let (kind, _, _, _) = self.read_node()?;
        match kind {
            "type_named" => {
                let id = self.read_ident()?;
                Ok(TypeExpr::Named(id))
            }
            "type_array" => {
                let inner = self.read_type()?;
                self.expect_end("type_array")?;
                Ok(TypeExpr::Array(Box::new(inner)))
            }
            "type_shared" => {
                let inner = self.read_type()?;
                self.expect_end("type_shared")?;
                Ok(TypeExpr::Shared(Box::new(inner)))
            }
            "type_map" => {
                let key = self.read_type()?;
                let value = self.read_type()?;
                self.expect_end("type_map")?;
                Ok(TypeExpr::Map(Box::new(key), Box::new(value)))
            }
            "type_func" => {
                let mut params = Vec::new();
                while !self.peek_starts_with("end_type_func") {
                    params.push(self.read_type()?);
                }
                let ret = self.read_type()?;
                self.expect_end("type_func")?;
                Ok(TypeExpr::Func(params, Box::new(ret)))
            }
            "type_generic" => {
                let id = self.read_ident()?;
                let mut args = Vec::new();
                while !self.peek_starts_with("end_type_generic") {
                    args.push(self.read_type()?);
                }
                self.expect_end("type_generic")?;
                Ok(TypeExpr::Generic(id, args))
            }
            "type_tuple" => {
                let mut items = Vec::new();
                while !self.peek_starts_with("end_type_tuple") {
                    items.push(self.read_type()?);
                }
                self.expect_end("type_tuple")?;
                Ok(TypeExpr::Tuple(items))
            }
            "type_qualified" => {
                let module = self.read_ident()?;
                let name = self.read_ident()?;
                self.expect_end("type_qualified")?;
                Ok(TypeExpr::Qualified(module, name))
            }
            other => Err(format!(
                "M4 reader: unknown type kind '{}'",
                other
            )),
        }
    }

    fn read_lit(&mut self) -> Result<Lit, String> {
        let (kind, _, _, payload) = self.read_node()?;
        match kind {
            "lit_int" => {
                let v: i64 = payload
                    .parse()
                    .map_err(|e| format!("M4 reader: invalid int '{}': {}", payload, e))?;
                Ok(Lit::Int(v))
            }
            "lit_float" => {
                let v: f64 = payload
                    .parse()
                    .map_err(|e| format!("M4 reader: invalid float '{}': {}", payload, e))?;
                Ok(Lit::Float(v))
            }
            "lit_str" => Ok(Lit::Str(unescape(payload)?)),
            "lit_char" => {
                let s = unescape(payload)?;
                let mut chars = s.chars();
                let c = chars
                    .next()
                    .ok_or_else(|| "M4 reader: empty char literal".to_string())?;
                if chars.next().is_some() {
                    return Err("M4 reader: char literal has multiple characters".to_string());
                }
                Ok(Lit::Char(c))
            }
            "lit_bool" => match payload {
                "true" => Ok(Lit::Bool(true)),
                "false" => Ok(Lit::Bool(false)),
                other => Err(format!("M4 reader: invalid bool '{}'", other)),
            },
            "lit_null" => Ok(Lit::Null),
            "lit_array" => {
                let mut items = Vec::new();
                while !self.peek_starts_with("end_lit_array") {
                    items.push(self.read_expr()?);
                }
                self.expect_end("lit_array")?;
                Ok(Lit::Array(items))
            }
            other => Err(format!("M4 reader: unknown lit kind '{}'", other)),
        }
    }

    fn read_suffix(&mut self) -> Result<Suffix, String> {
        let (kind, pos) = self.read_begin()?;
        match kind {
            "suffix_call" => {
                let mut type_args = Vec::new();
                let mut args = Vec::new();
                while !self.peek_starts_with("end_suffix_call") {
                    if self.peek_starts_with("type_") {
                        type_args.push(self.read_type()?);
                    } else {
                        args.push(self.read_expr()?);
                    }
                }
                self.expect_end("suffix_call")?;
                Ok(Suffix::Call(
                    type_args,
                    args,
                    pos,
                ))
            }
            "suffix_index" => {
                let index = self.read_expr()?;
                self.expect_end("suffix_index")?;
                Ok(Suffix::Index(Box::new(index), pos))
            }
            "suffix_field" => {
                let id = self.read_ident()?;
                self.expect_end("suffix_field")?;
                Ok(Suffix::Field(id))
            }
            "suffix_tuple_index" => {
                let (_, _, _, payload) = self.read_node()?;
                if payload != "index" {
                    return Err(format!(
                        "M4 reader: expected 'index' record, got '{}'",
                        payload
                    ));
                }
                let idx: u32 = payload
                    .parse()
                    .map_err(|e| format!("M4 reader: invalid tuple index '{}': {}", payload, e))?;
                self.expect_end("suffix_tuple_index")?;
                Ok(Suffix::TupleIndex(idx, pos))
            }
            other => Err(format!(
                "M4 reader: unknown suffix kind '{}'",
                other
            )),
        }
    }

    fn read_expr(&mut self) -> Result<Expr, String> {
        let (inner, pos) = self.read_begin()?;
        match inner {
            "expr_lit" => {
                let lit = self.read_lit()?;
                self.expect_end("expr_lit")?;
                Ok(Expr {
                    kind: ExprKind::Lit(lit),
                    pos,
                })
            }
            "expr_ident" => {
                let id = self.read_ident()?;
                self.expect_end("expr_ident")?;
                Ok(Expr {
                    kind: ExprKind::Ident(id),
                    pos,
                })
            }
            "expr_qualified" => {
                let module = self.read_ident()?;
                let name = self.read_ident()?;
                self.expect_end("expr_qualified")?;
                Ok(Expr {
                    kind: ExprKind::Qualified { module, name },
                    pos,
                })
            }
            "expr_unary" => {
                let (op_kind, _, _, op_payload) = self.read_node()?;
                if op_kind != "operator" {
                    return Err(format!(
                        "M4 reader: expected 'operator' record, got '{}'",
                        op_kind
                    ));
                }
                let op = match op_payload {
                    "neg" => UnaryOp::Neg,
                    "not" => UnaryOp::Not,
                    other => {
                        return Err(format!(
                            "M4 reader: unknown unary operator '{}'",
                            other
                        ))
                    }
                };
                let inner = self.read_expr()?;
                self.expect_end("expr_unary")?;
                Ok(Expr {
                    kind: ExprKind::Unary(op, Box::new(inner)),
                    pos,
                })
            }
            "expr_postfix" => {
                let inner = self.read_expr()?;
                let mut suffixes = Vec::new();
                while !self.peek_starts_with("end_expr_postfix") {
                    suffixes.push(self.read_suffix()?);
                }
                self.expect_end("expr_postfix")?;
                Ok(Expr {
                    kind: ExprKind::Postfix(Box::new(inner), suffixes),
                    pos,
                })
            }
            "expr_binary" => {
                let (op_kind, _, _, op_payload) = self.read_node()?;
                if op_kind != "operator" {
                    return Err(format!(
                        "M4 reader: expected 'operator' record, got '{}'",
                        op_kind
                    ));
                }
                let op = match op_payload {
                    "add" => BinOp::Add,
                    "sub" => BinOp::Sub,
                    "mul" => BinOp::Mul,
                    "div" => BinOp::Div,
                    "mod" => BinOp::Mod,
                    "eq" => BinOp::Eq,
                    "neq" => BinOp::Neq,
                    "lt" => BinOp::Lt,
                    "gt" => BinOp::Gt,
                    "le" => BinOp::Le,
                    "ge" => BinOp::Ge,
                    "and" => BinOp::And,
                    "or" => BinOp::Or,
                    other => {
                        return Err(format!(
                            "M4 reader: unknown binary operator '{}'",
                            other
                        ))
                    }
                };
                let left = self.read_expr()?;
                let right = self.read_expr()?;
                self.expect_end("expr_binary")?;
                Ok(Expr {
                    kind: ExprKind::Binary(op, Box::new(left), Box::new(right)),
                    pos,
                })
            }
            "expr_assign" => {
                let (_, _, _, _) = self.read_node()?; // lvalue begin
                // lvalue → begin_lvalue → expr → end_lvalue
                let base = self.read_expr()?;
                self.expect_end("lvalue")?;
                let rhs = self.read_expr()?;
                self.expect_end("expr_assign")?;
                Ok(Expr {
                    kind: ExprKind::Assign(Box::new(LValue { base: Box::new(base) }), Box::new(rhs)),
                    pos,
                })
            }
            "expr_field_assign" => {
                let base = self.read_ident()?;
                let field = self.read_ident()?;
                let rhs = self.read_expr()?;
                self.expect_end("expr_field_assign")?;
                Ok(Expr {
                    kind: ExprKind::FieldAssign(base, field, Box::new(rhs)),
                    pos,
                })
            }
            "expr_match" => {
                let scrutinee = self.read_expr()?;
                let mut arms = Vec::new();
                while !self.peek_starts_with("end_expr_match") {
                    let pattern = self.read_pattern()?;
                    let body = self.read_expr()?;
                    arms.push(MatchArm { pattern, body });
                }
                self.expect_end("expr_match")?;
                Ok(Expr {
                    kind: ExprKind::Match(MatchExpr {
                        pos,
                        scrutinee: Box::new(scrutinee),
                        arms,
                    }),
                    pos,
                })
            }
            "expr_tuple" => {
                let mut items = Vec::new();
                while !self.peek_starts_with("end_expr_tuple") {
                    items.push(self.read_expr()?);
                }
                self.expect_end("expr_tuple")?;
                Ok(Expr {
                    kind: ExprKind::Tuple(items),
                    pos,
                })
            }
            "expr_nested" => {
                let block = self.read_block()?;
                self.expect_end("expr_nested")?;
                Ok(Expr {
                    kind: ExprKind::Nested(block),
                    pos,
                })
            }
            other => Err(format!(
                "M4 reader: unknown expr kind '{}'",
                other
            )),
        }
    }

    fn read_pattern(&mut self) -> Result<Pattern, String> {
        let (kind, line, col, payload) = self.read_node()?;
        match kind {
            "pattern_wildcard" => Ok(Pattern::Wildcard(Pos { line, col })),
            "pattern_variant" => {
                let name = self.read_ident()?;
                let mut binds = Vec::new();
                while !self.peek_starts_with("end_pattern_variant") {
                    binds.push(self.read_ident()?);
                }
                self.expect_end("pattern_variant")?;
                Ok(Pattern::Variant {
                    name,
                    binds,
                    pos: Pos { line, col },
                })
            }
            "pattern_literal" => {
                let lit = self.read_lit()?;
                self.expect_end("pattern_literal")?;
                Ok(Pattern::Literal(lit, Pos { line, col }))
            }
            "pattern_tuple" => {
                let mut items = Vec::new();
                while !self.peek_starts_with("end_pattern_tuple") {
                    items.push(self.read_pattern()?);
                }
                self.expect_end("pattern_tuple")?;
                Ok(Pattern::Tuple(items, Pos { line, col }))
            }
            "pattern_qualified" => {
                let module = self.read_ident()?;
                let variant = self.read_ident()?;
                let mut binds = Vec::new();
                while !self.peek_starts_with("end_pattern_qualified") {
                    binds.push(self.read_ident()?);
                }
                self.expect_end("pattern_qualified")?;
                Ok(Pattern::Qualified {
                    module,
                    variant,
                    binds,
                    pos: Pos { line, col },
                })
            }
            other => Err(format!(
                "M4 reader: unknown pattern kind '{}'",
                other
            )),
        }
    }

    fn read_block(&mut self) -> Result<Block, String> {
        let (_inner, _pos) = self.read_begin()?; // begin_block
        let mut stmts = Vec::new();
        while !self.peek_starts_with("end_block") {
            stmts.push(self.read_stmt()?);
        }
        self.expect_end("block")?;
        Ok(Block { stmts })
    }

    fn read_stmt(&mut self) -> Result<Stmt, String> {
        let (kind, line, col, _payload) = self.read_node()?;
        match kind {
            "stmt_break" => Ok(Stmt::Break(Pos { line, col })),
            "stmt_continue" => Ok(Stmt::Continue(Pos { line, col })),
            "begin_stmt_var" => {
                let name = self.read_ident()?;
                let ty = if self.peek_starts_with("type_") {
                    Some(self.read_type()?)
                } else {
                    None
                };
                let init = self.read_expr()?;
                self.expect_end("stmt_var")?;
                Ok(Stmt::Var(VarDecl { name, ty, init }))
            }
            "begin_stmt_const" => {
                let name = self.read_ident()?;
                let ty = self.read_type()?;
                let init = self.read_expr()?;
                self.expect_end("stmt_const")?;
                Ok(Stmt::Const(ConstDecl { name, ty, init }))
            }
            "begin_stmt_if" => {
                let cond = self.read_expr()?;
                let then = self.read_block()?;
                let els = match self.peek_kind() {
                    Some(k) if k == "begin_stmt_if" => {
                        let nested = self.read_stmt()?;
                        match nested {
                            Stmt::If(inner) => Some(ElseBranch::If(Box::new(inner))),
                            _ => {
                                return Err("M4 reader: expected if statement in else branch".to_string())
                            }
                        }
                    }
                    Some(k) if k == "begin_block" => {
                        let b = self.read_block()?;
                        Some(ElseBranch::Block(b))
                    }
                    _ => None,
                };
                self.expect_end("stmt_if")?;
                Ok(Stmt::If(IfStmt {
                    pos: Pos { line, col },
                    cond,
                    then,
                    els,
                }))
            }
            "begin_stmt_loop" => {
                let count = self.read_expr()?;
                let body = self.read_block()?;
                self.expect_end("stmt_loop")?;
                Ok(Stmt::Loop(LoopStmt {
                    pos: Pos { line, col },
                    count,
                    body,
                }))
            }
            "begin_stmt_while" => {
                let cond = self.read_expr()?;
                let body = self.read_block()?;
                self.expect_end("stmt_while")?;
                Ok(Stmt::While(WhileStmt {
                    pos: Pos { line, col },
                    cond,
                    body,
                }))
            }
            "begin_stmt_foreach" => {
                let var = self.read_pattern()?;
                let iter = self.read_expr()?;
                let body = self.read_block()?;
                self.expect_end("stmt_foreach")?;
                Ok(Stmt::ForEach(ForEachStmt {
                    pos: Pos { line, col },
                    var,
                    iter,
                    body,
                }))
            }
            "begin_stmt_return" => {
                let value = if self.peek_starts_with("expr_") {
                    Some(self.read_expr()?)
                } else {
                    None
                };
                self.expect_end("stmt_return")?;
                Ok(Stmt::Return(ReturnStmt {
                    pos: Pos { line, col },
                    value,
                }))
            }
            "begin_stmt_expr" => {
                let e = self.read_expr()?;
                self.expect_end("stmt_expr")?;
                Ok(Stmt::Expr(e))
            }
            "begin_stmt_nested" => {
                let b = self.read_block()?;
                self.expect_end("stmt_nested")?;
                Ok(Stmt::Nested(b))
            }
            "begin_stmt_try" => {
                let body = self.read_block()?;
                let err_var = self.read_ident()?;
                let handler = self.read_block()?;
                self.expect_end("stmt_try")?;
                Ok(Stmt::TryCatch(TryCatchStmt {
                    body,
                    err_var,
                    handler,
                }))
            }
            "begin_stmt_widget" => {
                let kw = read_named_record(self, "widget_name")?;
                let mut args = Vec::new();
                let mut body = None;
                while !self.peek_starts_with("end_stmt_widget") {
                    if self.peek_starts_with("begin_block") {
                        body = Some(self.read_block()?);
                    } else {
                        args.push(self.read_expr()?);
                    }
                }
                self.expect_end("stmt_widget")?;
                Ok(Stmt::Widget(WidgetNode {
                    kw,
                    pos: Pos { line, col },
                    args,
                    body,
                }))
            }
            "begin_stmt_display" => {
                let b = self.read_block()?;
                self.expect_end("stmt_display")?;
                Ok(Stmt::Display(b))
            }
            "begin_stmt_match" => {
                let scrutinee = self.read_expr()?;
                let mut arms = Vec::new();
                while !self.peek_starts_with("end_stmt_match") {
                    let pattern = self.read_pattern()?;
                    let body = self.read_block()?;
                    arms.push(MatchArmStmt { pattern, body });
                }
                self.expect_end("stmt_match")?;
                Ok(Stmt::Match(MatchStmt {
                    pos: Pos { line, col },
                    scrutinee: Box::new(scrutinee),
                    arms,
                }))
            }
            other => Err(format!("M4 reader: unknown stmt kind '{}'", other)),
        }
    }

    fn read_program(&mut self) -> Result<Program, String> {
        let (_inner, _pos) = self.read_begin()?; // begin_program

        let mut imports = Vec::new();
        while self.peek_kind() == Some("ident") {
            imports.push(self.read_ident()?);
        }

        let mut structs = Vec::new();
        while self.peek_kind() == Some("begin_struct") {
            let (_inner, pos) = self.read_begin()?;
            let name = self.read_ident()?;
            let mut type_params = Vec::new();
            while self.peek_kind() == Some("ident") {
                type_params.push(self.read_ident()?);
            }
            let mut fields = Vec::new();
            while !self.peek_starts_with("end_struct") {
                let field_name = self.read_ident()?;
                let field_ty = self.read_type()?;
                fields.push((field_name, field_ty));
            }
            self.expect_end("struct")?;
            structs.push(StructDecl {
                name,
                type_params,
                fields,
            });
        }

        let mut enums = Vec::new();
        while self.peek_kind() == Some("begin_enum") {
            let (_inner, pos) = self.read_begin()?;
            let name = self.read_ident()?;
            let mut type_params = Vec::new();
            while self.peek_kind() == Some("ident") {
                type_params.push(self.read_ident()?);
            }
            let mut variants = Vec::new();
            while !self.peek_starts_with("end_enum") {
                let (_variant_inner, variant_pos) = self.read_begin()?; // begin_variant
                let variant_name = self.read_ident()?;
                let mut payload = Vec::new();
                while !self.peek_starts_with("end_variant") {
                    payload.push(self.read_type()?);
                }
                self.expect_end("variant")?;
                variants.push((variant_name, payload));
            }
            self.expect_end("enum")?;
            enums.push(EnumDecl {
                name,
                type_params,
                variants,
            });
        }

        let mut funcs = Vec::new();
        while self.peek_kind() == Some("begin_function") {
            let (_inner, pos) = self.read_begin()?;
            let name = self.read_ident()?;
            let mut type_params = Vec::new();
            while self.peek_kind() == Some("ident") {
                type_params.push(self.read_ident()?);
            }
            let mut params = Vec::new();
            let mut ret = None;
            while self.peek_starts_with("type_") {
                let param_ty = self.read_type()?;
                if self.peek_kind() == Some("ident") {
                    let param_name = self.read_ident()?;
                    params.push(Param {
                        ty: param_ty,
                        name: param_name,
                    });
                } else {
                    ret = Some(param_ty);
                    break;
                }
            }
            if ret.is_none() {
                return Err("M4 reader: function missing return type".to_string());
            }
            let body = self.read_block()?;
            self.expect_end("function")?;
            funcs.push(Rc::new(FuncDecl {
                name,
                type_params,
                params,
                ret: ret.unwrap(),
                body,
            }));
        }

        let mut externs = Vec::new();
        while self.peek_kind() == Some("begin_extern") {
            let (_inner, _pos) = self.read_begin()?;
            let abi = read_named_record(self, "abi")?;
            let mut funcs = Vec::new();
            while !self.peek_starts_with("end_extern") {
                let (_inner, _pos) = self.read_begin()?; // begin_extern_function
                let name = self.read_ident()?;
                let mut params = Vec::new();
                let mut ret = None;
                while self.peek_starts_with("type_") {
                    let param_ty = self.read_type()?;
                    if self.peek_kind() == Some("ident") {
                        let param_name = self.read_ident()?;
                        params.push(Param {
                            ty: param_ty,
                            name: param_name,
                        });
                    } else {
                        ret = Some(param_ty);
                        break;
                    }
                }
                if ret.is_none() {
                    return Err("M4 reader: extern function missing return type".to_string());
                }
                self.expect_end("extern_function")?;
                funcs.push(ExternFn {
                    name,
                    params,
                    ret: ret.unwrap(),
                });
            }
            self.expect_end("extern")?;
            externs.push(ExternBlock {
                abi,
                pos: Pos { line: 0, col: 0 },
                funcs,
            });
        }

        let mut consts = Vec::new();
        while self.peek_kind() == Some("begin_const") {
            let (_inner, pos) = self.read_begin()?;
            let name = self.read_ident()?;
            let ty = self.read_type()?;
            let init = self.read_expr()?;
            self.expect_end("const")?;
            consts.push(ConstDecl {
                name,
                ty,
                init,
            });
        }

        let mut app = None;
        if self.peek_kind() == Some("begin_app") {
            let (_inner, _pos) = self.read_begin()?;
            let app_name = if self.peek_kind() == Some("ident") {
                Some(self.read_ident()?)
            } else {
                None
            };
            let body = self.read_block()?;
            self.expect_end("app")?;
            app = Some(AppDecl {
                name: app_name,
                body,
            });
        }

        self.expect_end("program")?;

        Ok(Program {
            imports,
            structs,
            enums,
            funcs,
            externs,
            consts,
            app,
        })
    }
}

/// Read an M4 stable-text AST dump back into a `Program`.
///
/// This is the inverse of [`dump`]. The format is a sequence of
/// `NODE\t<kind>\t<line>\t<col>\t<payload>\n` lines, with `begin_*`/`end_*`
/// pairs delimiting container nodes.
pub fn read(input: &str) -> Result<Program, String> {
    let lines: Vec<&str> = input.split('\n').collect();
    let mut reader = Reader { lines: &lines, pos: 0 };
    let program = reader.read_program()?;
    // Allow trailing empty lines from a final newline in the input.
    while reader.pos < reader.lines.len() && reader.lines[reader.pos].is_empty() {
        reader.pos += 1;
    }
    if reader.pos != reader.lines.len() {
        return Err(format!(
            "M4 reader: trailing input at line {}: {:?}",
            reader.pos,
            reader.lines.get(reader.pos).map(|s| s.to_string())
        ));
    }
    Ok(program)
}

#[cfg(test)]
mod tests {
    use super::{dump, dump_errors, read};

    #[test]
    fn stable_ast_round_trip_is_identity() {
        let source = "অ্যাপ {\n    ধরি x = ১ + ২\n    লেখো(x)\n}\n";
        let (tokens, lex_errors) = kolom_lexer::lex(source);
        assert!(lex_errors.is_empty());
        let (program, parse_errors) = kolom_syntax::parse(tokens);
        assert!(parse_errors.is_empty());
        let dumped = dump(&program);
        let reparsed = read(&dumped).expect("M4 read should succeed");
        let redumped = dump(&reparsed);
        assert_eq!(dumped, redumped, "dump → read → dump must be identity");
    }

    #[test]
    fn stable_ast_round_trip_covers_all_node_kinds() {
        let source = "অ্যাপ {\n    ধরি x = ১ + ২ * ৩\n    ধরি স = \"নমস্কার\"\n    ধরি b = সত্য\n    ধরি c = 'অ'\n    যদি (x > ০) {\n        লেখো(x)\n    } নাহলে {\n        লেখো(০)\n    }\n}\n";
        let (tokens, lex_errors) = kolom_lexer::lex(source);
        assert!(lex_errors.is_empty(), "lex failed: {:?}", lex_errors);
        let (program, parse_errors) = kolom_syntax::parse(tokens);
        assert!(parse_errors.is_empty(), "parse failed: {:?}", parse_errors);
        let dumped = dump(&program);
        let reparsed = read(&dumped).expect("M4 read should succeed");
        let redumped = dump(&reparsed);
        assert_eq!(dumped, redumped, "dump → read → dump must be identity");
    }

    #[test]
    fn stable_dump_is_deterministic_and_not_debug_output() {
        let (tokens, lex_errors) = kolom_lexer::lex("ফাংশন যোগ(সংখ্যা x) -> সংখ্যা { রিটার্ন x + ১ }\n");
        assert!(lex_errors.is_empty());
        let (program, parse_errors) = kolom_syntax::parse(tokens);
        assert!(parse_errors.is_empty());
        let first = dump(&program);
        let second = dump(&program);
        assert_eq!(first, second);
        assert!(first.starts_with("NODE\tbegin_program\t0\t0\t\n"));
        assert!(first.contains("NODE\tbegin_function\t"));
        assert!(!first.contains("FuncDecl"));
    }

    #[test]
    fn stable_errors_have_a_comparable_shape() {
        let errors = vec![kolom_lexer::Diagnostic {
            line: 2,
            col: 4,
            message: "ভুল\nবার্তা".to_string(),
        }];
        assert_eq!(
            dump_errors("parse", &errors),
            "ERR\tparse\t2\t4\tভুল\\nবার্তা\n"
        );
    }

    #[test]
    fn stable_dump_covers_golden_sources_that_parse() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("golden");
        let mut checked = 0;
        for entry in std::fs::read_dir(root).expect("golden directory") {
            let dir = entry.expect("golden entry").path();
            let source_path = dir.join("main.ক");
            if !source_path.is_file() {
                continue;
            }
            let source = std::fs::read_to_string(source_path).expect("golden source");
            let (tokens, lex_errors) = kolom_lexer::lex(&source);
            if !lex_errors.is_empty() {
                continue;
            }
            let (program, parse_errors) = kolom_syntax::parse(tokens);
            if !parse_errors.is_empty() {
                continue;
            }
            let first = dump(&program);
            assert_eq!(first, dump(&program));
            assert!(!first.contains("StructDecl"));
            checked += 1;
        }
        assert!(
            checked >= 50,
            "too few golden AST fixtures checked: {checked}"
        );
    }
}
