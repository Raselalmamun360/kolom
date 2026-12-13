//! Cranelift codegen. Milestone 1 covered the core language (literals,
//! variables, arithmetic, control flow, functions, `লেখো`). Milestone 2
//! adds containers + ownership: arrays, structs (real identity — not the
//! "struct is secretly a string-keyed map" trick the C backend uses),
//! `শেয়ার` (শেয়ার) refcounted boxes, and the `দৈর্ঘ্য`/`কপি`/`লেখায়`/
//! `শেয়ার_করো` builtins. Still no stdlib modules or the UI engine
//! (M3/M4), and refcounting here is intentionally the same *uniform*
//! scheme the C backend uses (decref every owning scope-local at scope
//! exit, incref on every ident-to-new-binding copy) rather than a precise
//! move analysis — see the plan doc's note on this judgment call.
//!
//! Every Kolom value — scalar or heap pointer — now fits in exactly one
//! Cranelift value (i64/f64/i8/pointer), which is why `Sym`/`CVal` dropped
//! the two-value Txt representation M1 used. Heap-backed values (Txt/Arr/
//! Tuple/Shared/Struct) share a leading `rc: i64` header; see kolom-runtime
//! for the actual heap layouts.
//!
//! Known ownership simplifications: scope-exit decref is skipped on early
//! return/break/continue (leaks rather than double-frees), and maps do not
//! yet have type-aware callbacks for releasing owning values.

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::MemFlagsData;
use cranelift_codegen::ir::{
    types, AbiParam, BlockArg, InstBuilder, Signature, StackSlotData, StackSlotKind,
    Type as ClifType, Value,
};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use std::collections::{HashMap, HashSet};

use kolom_sema::Ty;
use kolom_syntax::ast::*;

#[derive(Clone)]
enum CVal {
    Num(Value),
    Dec(Value),
    Bool(Value),
    Ch(Value),
    Txt(Value),
    Arr(Value, Box<Ty>),
    Tuple(Value, Vec<Ty>),
    Struct(Value, String),
    Enum(Value, String, Vec<Ty>),
    Shared(Value, Box<Ty>),
    Map(Value, Box<Ty>, Box<Ty>),
    Func(Value, Box<Ty>, Option<Value>, Vec<String>), // ptr, type, optional env ptr, semantic free vars
    Void,
}

fn cval_value(v: &CVal) -> Value {
    match v {
        CVal::Num(x)
        | CVal::Dec(x)
        | CVal::Bool(x)
        | CVal::Ch(x)
        | CVal::Txt(x)
        | CVal::Arr(x, _)
        | CVal::Tuple(x, _)
        | CVal::Shared(x, _)
        | CVal::Struct(x, _)
        | CVal::Enum(x, _, _)
        | CVal::Map(x, _, _) => *x,
        CVal::Func(x, _, _, _) => *x,
        CVal::Void => panic!("internal: void has no value"),
    }
}

fn cval_ty(v: &CVal) -> Ty {
    match v {
        CVal::Num(_) => Ty::Num,
        CVal::Dec(_) => Ty::Dec,
        CVal::Bool(_) => Ty::Bool,
        CVal::Ch(_) => Ty::Ch,
        CVal::Txt(_) => Ty::Txt,
        CVal::Func(_, _, _, _) => Ty::Func(Vec::new(), Box::new(Ty::Num)),
        CVal::Arr(_, t) => Ty::Arr(t.clone()),
        CVal::Tuple(_, items) => Ty::Tuple(items.clone()),
        CVal::Shared(_, t) => Ty::Shared(t.clone()),
        CVal::Struct(_, n) => Ty::Struct(n.clone(), vec![]),
        CVal::Enum(_, n, args) => Ty::Enum(n.clone(), args.clone()),
        CVal::Map(_, k, v) => Ty::Map(k.clone(), v.clone()),
        CVal::Void => Ty::Null,
    }
}

fn is_owning(ty: &Ty) -> bool {
    matches!(
        ty,
        Ty::Txt
            | Ty::Arr(_)
            | Ty::Tuple(_)
            | Ty::Shared(_)
            | Ty::Struct(_, _)
            | Ty::Enum(_, _)
            | Ty::Map(_, _)
            | Ty::Func(_, _)
    )
}

fn tuple_layout_name(items: &[Ty]) -> String {
    format!("$tuple${}", hex(&format!("{:?}", items)))
}

fn is_access_suffix(suffix: &Suffix) -> bool {
    matches!(
        suffix,
        Suffix::Index(..) | Suffix::Field(_) | Suffix::TupleIndex(..)
    )
}

fn ty_contains_unknown(ty: &Ty) -> bool {
    match ty {
        Ty::Unknown | Ty::Err => true,
        Ty::Arr(inner) | Ty::Shared(inner) => ty_contains_unknown(inner),
        Ty::Map(k, v) => ty_contains_unknown(k) || ty_contains_unknown(v),
        Ty::Func(params, ret) => {
            params.iter().any(ty_contains_unknown) || ty_contains_unknown(ret)
        }
        Ty::Enum(_, args) => args.iter().any(ty_contains_unknown),
        Ty::Struct(_, args) => args.iter().any(ty_contains_unknown),
        _ => false,
    }
}

/// Type compatibility that treats `Shared(X)` and `X` as equivalent — the
/// self-hosted sources model `শেয়ার_করো_টাইপ` as an identity that still
/// carries the `শেয়ার` wrapper in the enum payload, so a plain value is
/// accepted where a shared one is declared (and vice-versa).
fn ty_compatible(a: &Ty, b: &Ty) -> bool {
    if a == b {
        return true;
    }
    match (a, b) {
        (Ty::Shared(x), y) | (y, Ty::Shared(x)) => ty_compatible(x, y),
        (Ty::Arr(x), Ty::Arr(y)) => ty_compatible(x, y),
        (Ty::Map(k1, v1), Ty::Map(k2, v2)) => ty_compatible(k1, k2) && ty_compatible(v1, v2),
        _ => false,
    }
}

/// A "simple scalar" type is a concrete primitive — the only case where a
/// codegen-time enum-payload type check adds value beyond sema's own checks.
fn is_simple_scalar(ty: &Ty) -> bool {
    matches!(
        ty,
        Ty::Num | Ty::Dec | Ty::Txt | Ty::Bool | Ty::Ch | Ty::Null
    )
}

/// Replaces the generic `Unknown`/`Err` placeholders in an enum variant's
/// declared payload with the concrete type arguments carried by the scrutinee
/// `CVal::Enum`. For `বিকল্প<বাইন্ডিং>`'s `কিছু_বি(binding)` this substitutes
/// the single `Unknown` payload with `বাইন্ডিং`, so the bound variable gets a
/// usable struct type instead of `Unknown`.
fn substitute_unknown(payload: &[Ty], args: &[Ty]) -> Vec<Ty> {
    let mut arg_idx = 0usize;
    payload
        .iter()
        .map(|t| {
            if matches!(t, Ty::Unknown | Ty::Err) {
                let replacement = args
                    .get(arg_idx)
                    .cloned()
                    .unwrap_or_else(|| t.clone());
                arg_idx += 1;
                replacement
            } else {
                t.clone()
            }
        })
        .collect()
}

/// Runtime entry points that can report a failure — the complete set of
/// places a Kolom program can raise one, since the language has no `throw`.
///
/// Inside a `চেষ্টা` block, generated code polls immediately after each of
/// these. Polling once per *statement* is not enough: `রিটার্ন ফাইল.পড়ো(পথ)`
/// would return the failed call's placeholder before any statement boundary
/// arrived, and `যদি (ফাইল.পড়ো(পথ) == "ক")` would branch on it.
const FALLIBLE_RT: &[&str] = &[
    "kl_char_from_num",
    "kl_char_to_text",
    "kl_str_char_at",
    "kl_io_write_file",
    "kl_io_append_file",
    "kl_io_read_file",
    "kl_io_read_lines",
    "kl_fs_mkdir",
    "kl_fs_remove",
    "kl_fs_rmdir_all",
    "kl_fs_copy",
    "kl_fs_copy_dir_all",
    "kl_fs_rename",
    "kl_fs_size",
    "kl_fs_mtime_ms",
    "kl_fs_cwd",
    "kl_map_missing_key",
    "kl_net_connect",
    "kl_net_send",
    "kl_net_recv",
    "kl_fail_div_zero",
    "kl_match_fail",
    "kl_mat_vec_add",
    "kl_mat_vec_sub",
    "kl_mat_dot",
    "kl_mat_cross",
    "kl_mat_add",
    "kl_mat_sub",
    "kl_mat_mul",
    "kl_mat_vec_mul",
    "kl_mat_transpose",
    "kl_mat_det",
    "kl_mat_trace",
    "kl_mat_inv",
    "kl_mat_identity",
    "kl_mat_zeros",
    "kl_geo_polygon_area",
    "kl_geo_point_in_polygon",
    "kl_geo_regular_polygon",
    "kl_geo_ellipse_points",
    "kl_geo_line_intersect",
    "kl_stat_sum",
    "kl_stat_mean",
    "kl_stat_median",
    "kl_stat_mode",
    "kl_stat_variance",
    "kl_stat_stddev",
    "kl_stat_covariance",
    "kl_stat_correlation",
    "kl_stat_linreg",
    "kl_parse_num",
    "kl_parse_dec",
];

#[derive(Clone)]
struct Sym {
    ty: Ty,
    var: Variable,
}

#[derive(Clone)]
struct FuncInfo {
    id: FuncId,
    params: Vec<Ty>,
    ret: Ty,
    free_vars: Vec<String>,
    is_extern: bool,
}

#[derive(Clone)]
struct StructLayout {
    fields: Vec<(String, Ty)>,
    /// Decrefs this struct's owning *fields* — called by `kl_struct_decref`
    /// only once the struct's own refcount has hit zero. Not itself a
    /// complete decref; see `full_decref_id`.
    drop_id: FuncId,
    /// A complete `fn(*mut u8)` decref of one struct instance: decrement
    /// its own refcount, and free (via `drop_id`, then dealloc) if that hit
    /// zero. `Txt`/`Arr`/`Shared` each get this for free from a single
    /// generic runtime `*_decref` function; a struct's per-type field
    /// layout means every struct type needs its own, which is why this
    /// exists as a second generated function alongside `drop_id` rather
    /// than folding into it. Used as the `drop_elem`/`drop_payload`
    /// callback wherever a struct is held by an array or `শেয়ার` cell.
    full_decref_id: FuncId,
}

#[derive(Clone)]
struct EnumVariantLayout {
    name: String,
    tag: i64,
    payload: Vec<Ty>,
}

#[derive(Clone)]
struct EnumLayout {
    variants: Vec<EnumVariantLayout>,
    max_payload: usize,
    drop_id: FuncId,
    full_decref_id: FuncId,
}

struct LoopCtx {
    continue_block: cranelift_codegen::ir::Block,
    break_block: cranelift_codegen::ir::Block,
    /// `Gen::try_depth` as it stood when this loop was entered. `বিরতি`/`চলবে`
    /// may jump out of `চেষ্টা` blocks opened inside the loop, and each of
    /// those has to be closed on the way out — see `unwind_tries`.
    try_depth: usize,
}

enum ArrayLocation {
    Local(Variable),
    Slot(Value),
}

struct Env {
    scopes: Vec<HashMap<String, Sym>>,
}

impl Env {
    fn new() -> Self {
        Env { scopes: Vec::new() }
    }
    fn push(&mut self) {
        self.scopes.push(HashMap::new());
    }
    fn pop_scope(&mut self) -> HashMap<String, Sym> {
        self.scopes.pop().unwrap_or_default()
    }
    fn insert(&mut self, name: String, sym: Sym) {
        self.scopes
            .last_mut()
            .expect("scope stack empty")
            .insert(name, sym);
    }
    fn lookup(&self, name: &str) -> Option<Sym> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.get(name) {
                return Some(v.clone());
            }
        }
        None
    }
}

fn resolve_type(te: &TypeExpr, enum_names: &HashSet<String>) -> Ty {
    match te {
        TypeExpr::Named(id) => match id.name.as_str() {
            "সংখ্যা" => Ty::Num,
            "দশমিক" => Ty::Dec,
            "লেখা" => Ty::Txt,
            "বুলিয়ান" => Ty::Bool,
            "অক্ষর" => Ty::Ch,
            "ফাঁকা" => Ty::Null,
            other if enum_names.contains(other) => Ty::Enum(other.to_string(), vec![]),
            // Single-character names are generic type parameters (T, K, V, ...)
            // — treat as Unknown so codegen doesn't fail looking up a struct.
            other if other.len() == 1 => Ty::Unknown,
            other => Ty::Struct(other.to_string(), vec![]),
        },
        TypeExpr::Generic(id, args) => {
            let resolved: Vec<Ty> = args.iter().map(|a| resolve_type(a, enum_names)).collect();
            if enum_names.contains(&id.name) {
                Ty::Enum(id.name.clone(), resolved)
            } else {
                Ty::Struct(id.name.clone(), resolved)
            }
        }
        TypeExpr::Array(inner) => Ty::Arr(Box::new(resolve_type(inner, enum_names))),
        TypeExpr::Shared(inner) => Ty::Shared(Box::new(resolve_type(inner, enum_names))),
        TypeExpr::Map(k, v) => Ty::Map(
            Box::new(resolve_type(k, enum_names)),
            Box::new(resolve_type(v, enum_names)),
        ),
        // First-class function values are interpreter-only for now (see
        // kolom-interp's `Value::Func`) — a program that reaches this type
        // in native codegen fails gracefully at the point of use (`ধরি f =
        // বর্গ` lowers a bare Ident that isn't a local var, which
        // `lower_expr`'s `ExprKind::Ident` arm already rejects with "অজানা
        // ভ্যারিয়েবল") rather than here; this arm exists only so the match
        // stays exhaustive.
        TypeExpr::Func(params, ret) => Ty::Func(
            params
                .iter()
                .map(|param| resolve_type(param, enum_names))
                .collect(),
            Box::new(resolve_type(ret, enum_names)),
        ),
        // Generics support — `বাক্স<সংখ্যা>` resolves to the parameterized type.
        // Full generic type codegen is under implementation — currently supports
        // type-erased fallback for backwards compatibility.
        // A generic type parameter's own occurrences (`T` inside the
        // declaration) resolve as an ordinary unrecognized name here —
        // `Ty::Struct("T", [])` — which fails gracefully ("অজানা struct 'T'")
        // at the point layout is actually needed, same as এনাম/ফাংশন-টাইপ.
        TypeExpr::Generic(id, _) if enum_names.contains(&id.name) => {
            Ty::Enum(id.name.clone(), vec![])
        }
        TypeExpr::Generic(id, _) => Ty::Struct(id.name.clone(), vec![]),
        // Tuple types not yet supported in codegen
        TypeExpr::Tuple(items) => Ty::Tuple(
            items
                .iter()
                .map(|item| resolve_type(item, enum_names))
                .collect(),
        ),
        // Qualified types (module.TypeName) - treat as the type name for now
        TypeExpr::Qualified(_, name) if enum_names.contains(&name.name) => {
            Ty::Enum(name.name.clone(), vec![])
        }
        TypeExpr::Qualified(_, name) => Ty::Struct(name.name.clone(), vec![]),
    }
}

fn is_map_new_call(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Postfix(base, suffixes)
        if matches!(&base.kind, ExprKind::Ident(id) if id.name == "ম্যাপ_তৈরি")
        && matches!(suffixes.as_slice(), [Suffix::Call(_, args, _)] if suffixes.len() == 1))
}

fn hex(name: &str) -> String {
    let mut s = String::new();
    for b in name.as_bytes() {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

/// ASCII-mangles a (possibly non-ASCII) Kolom identifier into a safe object
/// symbol name.
fn mangle(name: &str) -> String {
    format!("kf_{}", hex(name))
}

fn mangle_drop(name: &str) -> String {
    format!("kd_{}", hex(name))
}

fn mangle_full_decref(name: &str) -> String {
    format!("kfd_{}", hex(name))
}

fn mangle_enum_drop(name: &str) -> String {
    format!("ked_{}", hex(name))
}

fn mangle_enum_full_decref(name: &str) -> String {
    format!("kefd_{}", hex(name))
}

pub struct Gen {
    module: ObjectModule,
    ptr_ty: ClifType,
    funcs: HashMap<String, FuncInfo>,
    structs: HashMap<String, StructLayout>,
    enum_names: HashSet<String>,
    enums: HashMap<String, EnumLayout>,
    /// Top-level `ধ্রুবক` initializers, keyed by name. Kolom constants are
    /// immutable, so rather than allocating globals these are re-lowered
    /// inline wherever the name is referenced — which also makes them
    /// visible inside function bodies without threading a global scope.
    ///
    /// This is wrong for a `শেয়ার T` constant, whose entire point is that
    /// every reference names the SAME mutable cell — re-lowering
    /// `শেয়ার_করো(...)` would allocate a fresh one each time. Those are kept
    /// out of this map and handled by `shared_consts` below instead.
    consts: HashMap<String, Expr>,
    /// `শেয়ার T` top-level constants: name -> (global data slot holding the
    /// cell pointer, the inner type `T`, the initializer). The slot is
    /// written once, in `lower_main`'s prologue; every reference loads the
    /// same pointer from it rather than re-running the initializer.
    shared_consts: HashMap<String, (DataId, Ty, Expr)>,
    /// `shared_consts`' keys, in declaration order — a `HashMap` doesn't
    /// iterate deterministically, and the prologue should initialize these
    /// in the order they were declared.
    shared_const_order: Vec<String>,
    str_counter: u32,

    print_num: FuncId,
    print_bool: FuncId,
    print_text: FuncId,
    num_to_text: FuncId,
    rc_incref: FuncId,
    str_new: FuncId,
    str_copy: FuncId,
    str_decref: FuncId,
    arr_new: FuncId,
    arr_len: FuncId,
    arr_get_ptr: FuncId,
    arr_push: FuncId,
    arr_push_grow: FuncId,
    arr_concat: FuncId,
    arr_decref: FuncId,
    shared_new: FuncId,
    shared_payload_ptr: FuncId,
    shared_decref: FuncId,
    struct_new: FuncId,
    struct_decref: FuncId,

    /// M3+ stdlib/map runtime imports, keyed by kolom-runtime symbol name —
    /// avoids one named `Gen` field per function for the ~40-function
    /// standard library (see `emit()`'s `stdlib_imports` table).
    rt: HashMap<&'static str, FuncId>,

    /// How many `চেষ্টা` blocks enclose the statement being lowered. Any jump
    /// that leaves them — `রিটার্ন`, `বিরতি`, `চলবে` — has to tell the runtime,
    /// or its depth counter would never come back down and later failures
    /// would be swallowed by a block that has already finished.
    try_depth: usize,

    /// Handler blocks of the enclosing `চেষ্টা` blocks, innermost last. Empty
    /// outside any block, which is what makes polling free in ordinary code:
    /// nothing is emitted at all.
    try_handlers: Vec<cranelift_codegen::ir::Block>,
}

impl Gen {
    fn resolve_type(&self, te: &TypeExpr) -> Ty {
        resolve_type(te, &self.enum_names)
    }

    /// Calls a named import from `rt` and returns its (single) result value.
    ///
    /// A fallible callee is followed by a poll, so the result cannot be used
    /// before the failure it stands in for has been noticed. The value stays
    /// usable across that poll: the block it was defined in dominates the one
    /// execution continues into.
    fn call_rt(&mut self, b: &mut FunctionBuilder, name: &str, args: &[Value]) -> Value {
        let id = *self
            .rt
            .get(name)
            .unwrap_or_else(|| panic!("internal: unknown runtime fn '{}'", name));
        let f = self.module.declare_func_in_func(id, b.func);
        let call = b.ins().call(f, args);
        let out = b.inst_results(call)[0];
        if FALLIBLE_RT.contains(&name) {
            self.maybe_poll(b);
        }
        out
    }

    /// Like `call_rt` but for void-returning imports.
    fn call_rt_void(&mut self, b: &mut FunctionBuilder, name: &str, args: &[Value]) {
        let id = *self
            .rt
            .get(name)
            .unwrap_or_else(|| panic!("internal: unknown runtime fn '{}'", name));
        let f = self.module.declare_func_in_func(id, b.func);
        b.ins().call(f, args);
        if FALLIBLE_RT.contains(&name) {
            self.maybe_poll(b);
        }
    }
    fn clif_ty_of(&self, ty: &Ty) -> ClifType {
        match ty {
            Ty::Num => types::I64,
            Ty::Dec => types::F64,
            Ty::Bool => types::I8,
            Ty::Ch => types::I64,
            _ => self.ptr_ty, // Txt/Arr/Shared/Struct: single heap pointer
        }
    }

    fn clif_types(&self, ty: &Ty) -> Result<Vec<ClifType>, String> {
        Ok(match ty {
            Ty::Null => vec![],
            Ty::Num
            | Ty::Dec
            | Ty::Bool
            | Ty::Ch
            | Ty::Txt
            | Ty::Arr(_)
            | Ty::Tuple(_)
            | Ty::Shared(_)
            | Ty::Struct(_, _)
            | Ty::Enum(_, _)
            | Ty::Map(_, _)
            | Ty::Func(_, _)
            | Ty::Unknown
            | Ty::Err => vec![self.clif_ty_of(ty)],
            other => return Err(format!("M3 codegen: টাইপ '{}' এখনো সমর্থিত নয়", other)),
        })
    }

    fn make_signature(&self, params: &[Ty], ret: &Ty) -> Result<Signature, String> {
        let mut sig = self.module.make_signature();
        for p in params {
            for t in self.clif_types(p)? {
                sig.params.push(AbiParam::new(t));
            }
        }
        for t in self.clif_types(ret)? {
            sig.returns.push(AbiParam::new(t));
        }
        Ok(sig)
    }

    fn wrap_cval(&self, ty: &Ty, v: Value) -> CVal {
        match ty {
            Ty::Num => CVal::Num(v),
            Ty::Dec => CVal::Dec(v),
            Ty::Bool => CVal::Bool(v),
            Ty::Ch => CVal::Ch(v),
            Ty::Txt => CVal::Txt(v),
            Ty::Arr(inner) => CVal::Arr(v, inner.clone()),
            Ty::Tuple(items) => CVal::Tuple(v, items.clone()),
            Ty::Shared(inner) => CVal::Shared(v, inner.clone()),
            Ty::Struct(name, _) => CVal::Struct(v, name.clone()),
            Ty::Enum(name, args) => CVal::Enum(v, name.clone(), args.clone()),
            Ty::Map(k, val) => CVal::Map(v, k.clone(), val.clone()),
            Ty::Func(params, ret) => CVal::Func(
                v,
                Box::new(Ty::Func(params.clone(), ret.clone())),
                None,
                Vec::new(),
            ),
            Ty::Unknown | Ty::Err => CVal::Num(v),
            _ => unreachable!("M3 codegen: unsupported wrapped type"),
        }
    }

    fn ensure_type_layouts(&mut self, ty: &Ty) -> Result<(), String> {
        match ty {
            Ty::Tuple(items) => {
                for item in items {
                    self.ensure_type_layouts(item)?;
                }
                let name = tuple_layout_name(items);
                if !self.structs.contains_key(&name) {
                    let mut sig = self.module.make_signature();
                    sig.params.push(AbiParam::new(self.ptr_ty));
                    let drop_id = self
                        .module
                        .declare_function(&mangle_drop(&name), Linkage::Local, &sig)
                        .map_err(|e| e.to_string())?;
                    let full_decref_id = self
                        .module
                        .declare_function(&mangle_full_decref(&name), Linkage::Local, &sig)
                        .map_err(|e| e.to_string())?;
                    let fields = items
                        .iter()
                        .enumerate()
                        .map(|(idx, item)| (idx.to_string(), item.clone()))
                        .collect();
                    self.structs.insert(
                        name,
                        StructLayout {
                            fields,
                            drop_id,
                            full_decref_id,
                        },
                    );
                }
            }
            Ty::Arr(inner) | Ty::Shared(inner) => self.ensure_type_layouts(inner)?,
            Ty::Map(key, value) => {
                self.ensure_type_layouts(key)?;
                self.ensure_type_layouts(value)?;
            }
            Ty::Func(params, ret) => {
                for param in params {
                    self.ensure_type_layouts(param)?;
                }
                self.ensure_type_layouts(ret)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn load_cval(&mut self, b: &mut FunctionBuilder, ty: &Ty, addr: Value, offset: i32) -> CVal {
        let cty = self.clif_ty_of(ty);
        let v = b.ins().load(cty, MemFlagsData::trusted(), addr, offset);
        self.wrap_cval(ty, v)
    }

    fn store_cval(&mut self, b: &mut FunctionBuilder, val: &CVal, addr: Value, offset: i32) {
        b.ins()
            .store(MemFlagsData::trusted(), cval_value(val), addr, offset);
    }

    /// Generic refcount bump — every heap type's allocation starts with the
    /// same `rc: i64` field, so one function works for all of them.
    fn emit_incref(&mut self, b: &mut FunctionBuilder, val: Value) {
        let f = self.module.declare_func_in_func(self.rc_incref, b.func);
        b.ins().call(f, &[val]);
    }

    fn emit_decref(&mut self, b: &mut FunctionBuilder, ty: &Ty, val: Value) -> Result<(), String> {
        match ty {
            Ty::Txt => {
                let f = self.module.declare_func_in_func(self.str_decref, b.func);
                b.ins().call(f, &[val]);
            }
            Ty::Arr(_) => {
                let f = self.module.declare_func_in_func(self.arr_decref, b.func);
                b.ins().call(f, &[val]);
            }
            Ty::Shared(_) => {
                let f = self.module.declare_func_in_func(self.shared_decref, b.func);
                b.ins().call(f, &[val]);
            }
            Ty::Struct(name, _) => {
                let layout = self
                    .structs
                    .get(name)
                    .cloned()
                    .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                let field_count = layout.fields.len() as i64;
                let drop_fref = self.module.declare_func_in_func(layout.drop_id, b.func);
                let drop_addr = b.ins().func_addr(self.ptr_ty, drop_fref);
                let fc_const = b.ins().iconst(types::I64, field_count);
                let f = self.module.declare_func_in_func(self.struct_decref, b.func);
                b.ins().call(f, &[val, fc_const, drop_addr]);
            }
            Ty::Enum(name, _) => {
                let layout = self
                    .enums
                    .get(name)
                    .cloned()
                    .ok_or_else(|| format!("অজানা enum '{}'", name))?;
                let drop_fref = self.module.declare_func_in_func(layout.drop_id, b.func);
                let drop_addr = b.ins().func_addr(self.ptr_ty, drop_fref);
                let field_count = b.ins().iconst(types::I64, (layout.max_payload + 1) as i64);
                let f = self.module.declare_func_in_func(self.struct_decref, b.func);
                b.ins().call(f, &[val, field_count, drop_addr]);
            }
            Ty::Tuple(items) => {
                self.ensure_type_layouts(ty)?;
                let name = tuple_layout_name(items);
                let layout = self
                    .structs
                    .get(&name)
                    .cloned()
                    .expect("tuple layout registered");
                let field_count = layout.fields.len() as i64;
                let drop_fref = self.module.declare_func_in_func(layout.drop_id, b.func);
                let drop_addr = b.ins().func_addr(self.ptr_ty, drop_fref);
                let fc_const = b.ins().iconst(types::I64, field_count);
                let f = self.module.declare_func_in_func(self.struct_decref, b.func);
                b.ins().call(f, &[val, fc_const, drop_addr]);
            }
            Ty::Map(_, _) => {
                self.call_rt_void(b, "kl_map_decref", &[val]);
            }
            Ty::Func(_, _) => {
                self.call_rt_void(b, "kl_closure_decref", &[val]);
            }
            _ => {}
        }
        Ok(())
    }

    /// Address of the 1-arg `extern "C" fn(*mut u8)` that fully decrefs one
    /// value of `ty`, or a null constant for non-owning types. Used as the
    /// `drop_elem`/`drop_payload` callback stored in array/shared headers.
    fn drop_addr_for(&mut self, b: &mut FunctionBuilder, ty: &Ty) -> Result<Value, String> {
        Ok(match ty {
            Ty::Num | Ty::Dec | Ty::Bool | Ty::Ch => b.ins().iconst(self.ptr_ty, 0),
            Ty::Txt => {
                let f = self.module.declare_func_in_func(self.str_decref, b.func);
                b.ins().func_addr(self.ptr_ty, f)
            }
            Ty::Arr(_) => {
                let f = self.module.declare_func_in_func(self.arr_decref, b.func);
                b.ins().func_addr(self.ptr_ty, f)
            }
            Ty::Shared(_) => {
                let f = self.module.declare_func_in_func(self.shared_decref, b.func);
                b.ins().func_addr(self.ptr_ty, f)
            }
            Ty::Tuple(items) => {
                self.ensure_type_layouts(ty)?;
                let name = tuple_layout_name(items);
                let layout = self
                    .structs
                    .get(&name)
                    .cloned()
                    .expect("tuple layout registered");
                let f = self
                    .module
                    .declare_func_in_func(layout.full_decref_id, b.func);
                b.ins().func_addr(self.ptr_ty, f)
            }
            Ty::Struct(name, _) => {
                let layout = self
                    .structs
                    .get(name)
                    .cloned()
                    .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                let f = self
                    .module
                    .declare_func_in_func(layout.full_decref_id, b.func);
                b.ins().func_addr(self.ptr_ty, f)
            }
            Ty::Enum(name, _) => {
                let layout = self
                    .enums
                    .get(name)
                    .cloned()
                    .ok_or_else(|| format!("অজানা enum '{}'", name))?;
                let f = self
                    .module
                    .declare_func_in_func(layout.full_decref_id, b.func);
                b.ins().func_addr(self.ptr_ty, f)
            }
            Ty::Map(_, _) => {
                let id = *self.rt.get("kl_map_decref").expect("map decref imported");
                let f = self.module.declare_func_in_func(id, b.func);
                b.ins().func_addr(self.ptr_ty, f)
            }
            Ty::Func(_, _) => {
                let id = *self
                    .rt
                    .get("kl_closure_decref")
                    .expect("closure decref imported");
                let f = self.module.declare_func_in_func(id, b.func);
                b.ins().func_addr(self.ptr_ty, f)
            }
            Ty::Null | Ty::Unknown | Ty::Err => b.ins().iconst(self.ptr_ty, 0),
        })
    }

    fn bind_param(
        &self,
        b: &mut FunctionBuilder,
        ty: &Ty,
        block_params: &[Value],
        pidx: &mut usize,
    ) -> Sym {
        let cty = self.clif_ty_of(ty);
        let var = b.declare_var(cty);
        b.def_var(var, block_params[*pidx]);
        *pidx += 1;
        Sym {
            ty: ty.clone(),
            var,
        }
    }

    fn lower_lit(
        &mut self,
        b: &mut FunctionBuilder,
        lit: &Lit,
        env: &mut Env,
    ) -> Result<CVal, String> {
        match lit {
            Lit::Int(i) => Ok(CVal::Num(b.ins().iconst(types::I64, *i))),
            Lit::Float(f) => Ok(CVal::Dec(b.ins().f64const(*f))),
            Lit::Bool(v) => Ok(CVal::Bool(
                b.ins().iconst(types::I8, if *v { 1 } else { 0 }),
            )),
            Lit::Char(c) => Ok(CVal::Ch(b.ins().iconst(types::I64, *c as u32 as i64))),
            Lit::Str(s) => self.make_str(b, s.as_bytes()),
            Lit::Array(elems) => self.lower_array_lit(b, elems, env),
            Lit::Null => Ok(CVal::Void),
        }
    }

    /// Copies `bytes` (e.g. a literal's static rodata) into a fresh heap
    /// `kl_str` box (rc=1).
    fn make_str(&mut self, b: &mut FunctionBuilder, bytes: &[u8]) -> Result<CVal, String> {
        let name = format!("str${}", self.str_counter);
        self.str_counter += 1;
        let data_id = self
            .module
            .declare_data(&name, Linkage::Local, false, false)
            .map_err(|e| e.to_string())?;
        let mut dd = DataDescription::new();
        dd.define(bytes.to_vec().into_boxed_slice());
        self.module
            .define_data(data_id, &dd)
            .map_err(|e| e.to_string())?;
        let local = self.module.declare_data_in_func(data_id, b.func);
        let static_ptr = b.ins().symbol_value(self.ptr_ty, local);
        let len = b.ins().iconst(types::I64, bytes.len() as i64);
        let f = self.module.declare_func_in_func(self.str_new, b.func);
        let call = b.ins().call(f, &[static_ptr, len]);
        Ok(CVal::Txt(b.inst_results(call)[0]))
    }

    /// A zero-length array of `elem_ty`, for `[]` written against a
    /// `: Type[]` annotation (`grammer.md` §১১.৪) — the only place an empty
    /// `ArrayLiteral` carries no element type of its own to infer from.
    fn lower_empty_array_lit(
        &mut self,
        b: &mut FunctionBuilder,
        elem_ty: Ty,
    ) -> Result<CVal, String> {
        let drop_addr = self.drop_addr_for(b, &elem_ty)?;
        let es_const = b.ins().iconst(types::I64, 8);
        let len_const = b.ins().iconst(types::I64, 0);
        let newf = self.module.declare_func_in_func(self.arr_new, b.func);
        let call = b.ins().call(newf, &[es_const, len_const, drop_addr]);
        Ok(CVal::Arr(b.inst_results(call)[0], Box::new(elem_ty)))
    }

    fn lower_array_lit(
        &mut self,
        b: &mut FunctionBuilder,
        elems: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if elems.is_empty() {
            // Empty array literal: use Unknown element type (the variable's
            // type annotation will constrain it at the binding site).
            let drop_addr = self.drop_addr_for(b, &Ty::Unknown)?;
            let es_const = b.ins().iconst(types::I64, 8);
            let len_const = b.ins().iconst(types::I64, 0);
            let newf = self.module.declare_func_in_func(self.arr_new, b.func);
            let call = b.ins().call(newf, &[es_const, len_const, drop_addr]);
            let arr_ptr = b.inst_results(call)[0];
            self.maybe_poll(b);
            return Ok(CVal::Arr(arr_ptr, Box::new(Ty::Unknown)));
        }
        let mut vals = Vec::with_capacity(elems.len());
        for e in elems {
            vals.push(self.lower_expr_for_binding(b, e, env)?);
        }
        let elem_ty = cval_ty(&vals[0]);
        let drop_addr = self.drop_addr_for(b, &elem_ty)?;
        let es_const = b.ins().iconst(types::I64, 8);
        let len_const = b.ins().iconst(types::I64, elems.len() as i64);
        let newf = self.module.declare_func_in_func(self.arr_new, b.func);
        let call = b.ins().call(newf, &[es_const, len_const, drop_addr]);
        let arr_ptr = b.inst_results(call)[0];

        let slot = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 0));
        for v in &vals {
            let addr = b.ins().stack_addr(self.ptr_ty, slot, 0);
            self.store_cval(b, v, addr, 0);
            let pushf = self.module.declare_func_in_func(self.arr_push, b.func);
            b.ins().call(pushf, &[arr_ptr, addr]);
        }
        Ok(CVal::Arr(arr_ptr, Box::new(elem_ty)))
    }

    fn lower_tuple_lit(
        &mut self,
        b: &mut FunctionBuilder,
        elems: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        let mut vals = Vec::with_capacity(elems.len());
        for elem in elems {
            vals.push(self.lower_expr_for_binding(b, elem, env)?);
        }
        let items: Vec<Ty> = vals.iter().map(cval_ty).collect();
        self.ensure_type_layouts(&Ty::Tuple(items.clone()))?;
        let count = b.ins().iconst(types::I64, items.len() as i64);
        let newf = self.module.declare_func_in_func(self.struct_new, b.func);
        let call = b.ins().call(newf, &[count]);
        let ptr = b.inst_results(call)[0];
        for (idx, val) in vals.iter().enumerate() {
            self.store_cval(b, val, ptr, (8 + idx * 8) as i32);
        }
        Ok(CVal::Tuple(ptr, items))
    }

    fn lower_unary(
        &mut self,
        b: &mut FunctionBuilder,
        op: UnaryOp,
        inner: &Expr,
        env: &mut Env,
    ) -> Result<CVal, String> {
        let v = self.lower_expr(b, inner, env)?;
        match (op, v) {
            (UnaryOp::Neg, CVal::Num(x)) => Ok(CVal::Num(b.ins().ineg(x))),
            (UnaryOp::Neg, CVal::Dec(x)) => Ok(CVal::Dec(b.ins().fneg(x))),
            (UnaryOp::Not, CVal::Bool(x)) => {
                let one = b.ins().iconst(types::I8, 1);
                Ok(CVal::Bool(b.ins().bxor(x, one)))
            }
            _ => Err("M2 codegen: ইউনারি অপারেটর টাইপ অমিল".into()),
        }
    }

    /// `dec_binop`, except `%` — Cranelift has no float-remainder
    /// instruction, so that one operator is routed to `kl_math_fmod` instead
    /// (`language.md` §৬ documents `%` as working on `দশমিক` same as every
    /// other arithmetic operator, so this needs to actually work, not just
    /// the ops that happened to map onto a single Cranelift instruction).
    fn dec_binop_or_mod(
        &mut self,
        b: &mut FunctionBuilder,
        op: BinOp,
        a: Value,
        c: Value,
    ) -> Result<CVal, String> {
        if op == BinOp::Mod {
            Ok(CVal::Dec(self.call_rt(b, "kl_math_fmod", &[a, c])))
        } else {
            dec_binop(b, op, a, c)
        }
    }

    fn lower_binary(
        &mut self,
        b: &mut FunctionBuilder,
        op: BinOp,
        l: &Expr,
        r: &Expr,
        env: &mut Env,
    ) -> Result<CVal, String> {
        let lv = self.lower_expr(b, l, env)?;
        let rv = self.lower_expr(b, r, env)?;
        let lt = cval_ty(&lv);
        let rt = cval_ty(&rv);
        match (lv, rv) {
            (CVal::Num(a), CVal::Num(c)) => match op {
                // `sdiv`/`srem` trap in hardware on a zero divisor, and a
                // hardware trap cannot be caught by `চেষ্টা`. Test first and
                // route a zero through the runtime instead.
                BinOp::Div | BinOp::Mod => Ok(CVal::Num(self.lower_int_div(b, op, a, c))),
                _ => num_binop(b, op, a, c),
            },
            (CVal::Dec(a), CVal::Dec(c)) => self.dec_binop_or_mod(b, op, a, c),
            // সংখ্যা/দশমিক mixed arithmetic promotes to দশমিক, matching
            // sema's `arith_num` (`language.md` §৬) — sema already accepts
            // these programs, so codegen has to actually handle them rather
            // than falling through to the "types don't match" error below.
            (CVal::Num(a), CVal::Dec(c)) => {
                let af = b.ins().fcvt_from_sint(types::F64, a);
                self.dec_binop_or_mod(b, op, af, c)
            }
            (CVal::Dec(a), CVal::Num(c)) => {
                let cf = b.ins().fcvt_from_sint(types::F64, c);
                self.dec_binop_or_mod(b, op, a, cf)
            }
            (CVal::Bool(a), CVal::Bool(c)) => bool_binop(b, op, a, c),
            (CVal::Ch(a), CVal::Ch(c)) => match op {
                BinOp::Eq => Ok(CVal::Bool(b.ins().icmp(IntCC::Equal, a, c))),
                BinOp::Neq => Ok(CVal::Bool(b.ins().icmp(IntCC::NotEqual, a, c))),
                BinOp::Lt => Ok(CVal::Bool(b.ins().icmp(IntCC::SignedLessThan, a, c))),
                BinOp::Gt => Ok(CVal::Bool(b.ins().icmp(IntCC::SignedGreaterThan, a, c))),
                BinOp::Le => Ok(CVal::Bool(b.ins().icmp(IntCC::SignedLessThanOrEqual, a, c))),
                BinOp::Ge => Ok(CVal::Bool(b.ins().icmp(
                    IntCC::SignedGreaterThanOrEqual,
                    a,
                    c,
                ))),
                _ => Err("'অক্ষর'-এ শুধু তুলনা সমর্থিত".into()),
            },
            (CVal::Txt(a), CVal::Txt(c)) => match op {
                BinOp::Add => Ok(CVal::Txt(self.call_rt(b, "kl_str_concat", &[a, c]))),
                // No dedicated string-equality runtime call exists (or is
                // needed): `a == c` iff they're the same length and `a`
                // starts with `c` — composed entirely from `kl_str_cplen`/
                // `kl_str_starts_with`, both already runtime exports used
                // elsewhere (`দৈর্ঘ্য`, `শুরুতে_আছে`), so no new runtime
                // surface for a comparison this fundamental (interp already
                // supports it via plain Rust `==` on `String`; this was the
                // one binary op missing on the compiled side).
                BinOp::Eq | BinOp::Neq => {
                    let len_a = self.call_rt(b, "kl_str_cplen", &[a]);
                    let len_c = self.call_rt(b, "kl_str_cplen", &[c]);
                    let same_len = b.ins().icmp(IntCC::Equal, len_a, len_c);
                    let starts = self.call_rt(b, "kl_str_starts_with", &[a, c]);
                    let eq = b.ins().band(same_len, starts);
                    if op == BinOp::Eq {
                        Ok(CVal::Bool(eq))
                    } else {
                        Ok(CVal::Bool(b.ins().icmp_imm_u(IntCC::Equal, eq, 0)))
                    }
                }
                _ => Err("M3 codegen: 'লেখা'-এ শুধু +/==/!= সমর্থিত".into()),
            },
            (CVal::Arr(a, ta), CVal::Arr(c, tc)) => {
                if ta != tc {
                    return Err("M2 codegen: ভিন্ন এলিমেন্ট টাইপের array যোগ করা যায় না".into());
                }
                if op != BinOp::Add {
                    return Err("M2 codegen: array-এ শুধু + সমর্থিত".into());
                }
                let f = self.module.declare_func_in_func(self.arr_concat, b.func);
                let call = b.ins().call(f, &[a, c]);
                Ok(CVal::Arr(b.inst_results(call)[0], ta))
            }
            (CVal::Enum(a, _, _), CVal::Enum(c, _, _)) => match op {
                BinOp::Eq | BinOp::Neq => {
                    let tag_a = b
                        .ins()
                        .load(self.ptr_ty, MemFlagsData::trusted(), a, 8);
                    let tag_c = b
                        .ins()
                        .load(self.ptr_ty, MemFlagsData::trusted(), c, 8);
                    let eq = b.ins().icmp(IntCC::Equal, tag_a, tag_c);
                    if op == BinOp::Eq {
                        Ok(CVal::Bool(eq))
                    } else {
                        Ok(CVal::Bool(b.ins().icmp_imm_u(IntCC::Equal, eq, 0)))
                    }
                }
                _ => Err("M3 codegen: enum-এ শুধু ==/!= সমর্থিত".into()),
            },
            _ => Err(format!(
                "M2 codegen: binary operator types don't match at {}:{}:{} (op {:?}, left {:?}, right {:?})",
                l.pos.line, l.pos.col, 0, op, lt, rt
            )),
        }
    }

    /// Evaluates `e`. If `e` is itself a plain variable read of an owning
    /// type, bumps its refcount first — this is the ONE place the uniform
    /// "incref on every copy-into-a-new-binding" rule is applied, used by
    /// every call site that stores a value into new persistent storage
    /// (`ধরি`/reassignment/array-element-write/field-write/`শেয়ার_করো`/
    /// struct-construction args/array-literal elements).
    fn lower_expr_for_binding(
        &mut self,
        b: &mut FunctionBuilder,
        e: &Expr,
        env: &mut Env,
    ) -> Result<CVal, String> {
        let v = self.lower_expr(b, e, env)?;
        let is_borrowed = match &e.kind {
            ExprKind::Ident(_) | ExprKind::Qualified { .. } => true,
            ExprKind::Postfix(base, suffixes) => {
                !suffixes.is_empty()
                    && suffixes.iter().all(is_access_suffix)
                    && matches!(base.kind, ExprKind::Ident(_) | ExprKind::Qualified { .. })
            }
            _ => false,
        };
        if is_borrowed {
            let ty = cval_ty(&v);
            if is_owning(&ty) {
                self.emit_incref(b, cval_value(&v));
            }
        }
        Ok(v)
    }

    fn lower_length(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 1 {
            return Err("M2 codegen: দৈর্ঘ্য() ঠিক একটি আর্গুমেন্ট নেয়".into());
        }
        let v = self.lower_expr(b, &args[0], env)?;
        match v {
            CVal::Arr(p, _) => {
                let f = self.module.declare_func_in_func(self.arr_len, b.func);
                let call = b.ins().call(f, &[p]);
                Ok(CVal::Num(b.inst_results(call)[0]))
            }
            // Codepoints, not bytes — matches the interpreter and C backend.
            CVal::Txt(p) => Ok(CVal::Num(self.call_rt(b, "kl_str_cplen", &[p]))),
            CVal::Map(p, ..) => Ok(CVal::Num(self.call_rt(b, "kl_map_len", &[p]))),
            _ => Err("M3 codegen: দৈর্ঘ্য() শুধু array/text/map-এ কাজ করে".into()),
        }
    }

    fn lower_map_new(
        &mut self,
        b: &mut FunctionBuilder,
        key_ty: &Ty,
        val_ty: &Ty,
    ) -> Result<CVal, String> {
        let key_kind = match key_ty {
            Ty::Txt => 0i64,
            Ty::Num => 1i64,
            other => return Err(format!("M3 codegen: ম্যাপ key '{}' সমর্থিত নয়", other)),
        };
        let kk = b.ins().iconst(types::I64, key_kind);
        let ptr = self.call_rt(b, "kl_map_new", &[kk]);
        Ok(CVal::Map(
            ptr,
            Box::new(key_ty.clone()),
            Box::new(val_ty.clone()),
        ))
    }

    fn map_key_bits(&mut self, _b: &mut FunctionBuilder, key: &CVal) -> Result<Value, String> {
        match key {
            CVal::Txt(p) => Ok(*p),
            CVal::Num(v) => Ok(*v),
            _ => Err("M3 codegen: ম্যাপ key 'লেখা' বা 'সংখ্যা' হতে হবে".into()),
        }
    }

    fn lower_map_contains(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 2 {
            return Err("M3 codegen: আছে_কি() ২টি আর্গুমেন্ট নেয়".into());
        }
        let mv = self.lower_expr(b, &args[0], env)?;
        let (map_ptr, _, _) = match mv {
            CVal::Map(p, k, v) => (p, k, v),
            _ => return Err("M3 codegen: আছে_কি() প্রথম আর্গুমেন্টে ম্যাপ প্রত্যাশিত".into()),
        };
        let kv = self.lower_expr(b, &args[1], env)?;
        let key_bits = self.map_key_bits(b, &kv)?;
        let slot = self.call_rt(b, "kl_map_find", &[map_ptr, key_bits]);
        let zero = b.ins().iconst(self.ptr_ty, 0);
        let found = b.ins().icmp(IntCC::NotEqual, slot, zero);
        Ok(CVal::Bool(found))
    }

    fn lower_map_keys(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 1 {
            return Err("M3 codegen: চাবি_গুলো() ১টি আর্গুমেন্ট নেয়".into());
        }
        let mv = self.lower_expr(b, &args[0], env)?;
        let map_ptr = match mv {
            CVal::Map(p, ..) => p,
            _ => return Err("M3 codegen: চাবি_গুলো() ম্যাপ প্রত্যাশিত".into()),
        };
        let arr_ptr = self.call_rt(b, "kl_map_keys", &[map_ptr]);
        Ok(CVal::Arr(arr_ptr, Box::new(Ty::Txt)))
    }

    fn lower_map_delete_key(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 2 {
            return Err("M3 codegen: চাবি_মুছো() ২টি আর্গুমেন্ট নেয়".into());
        }
        let mv = self.lower_expr(b, &args[0], env)?;
        let map_ptr = match mv {
            CVal::Map(p, ..) => p,
            _ => return Err("M3 codegen: চাবি_মুছো() প্রথম আর্গুমেন্টে ম্যাপ প্রত্যাশিত".into()),
        };
        let kv = self.lower_expr(b, &args[1], env)?;
        let key_bits = self.map_key_bits(b, &kv)?;
        self.call_rt_void(b, "kl_map_delete", &[map_ptr, key_bits]);
        Ok(CVal::Void)
    }

    fn lower_copy(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 1 {
            return Err("M2 codegen: কপি() ঠিক একটি আর্গুমেন্ট নেয়".into());
        }
        let v = self.lower_expr(b, &args[0], env)?;
        match v {
            CVal::Txt(p) => {
                let f = self.module.declare_func_in_func(self.str_copy, b.func);
                let call = b.ins().call(f, &[p]);
                Ok(CVal::Txt(b.inst_results(call)[0]))
            }
            _ => Err("M2 codegen: কপি() এখনো শুধু 'লেখা'-এ সমর্থিত".into()),
        }
    }

    /// Non-mutating: returns a fresh sorted array, source untouched. The
    /// element type is fixed by sema at compile time, so this picks a
    /// specific runtime entry point rather than needing one polymorphic fn.
    fn lower_sort(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 1 {
            return Err("M2 codegen: সাজাও() ঠিক একটি আর্গুমেন্ট নেয়".into());
        }
        let v = self.lower_expr(b, &args[0], env)?;
        match v {
            CVal::Arr(ptr, elem_ty) => {
                let rt = match *elem_ty {
                    Ty::Num => "kl_sort_num",
                    Ty::Dec => "kl_sort_dec",
                    Ty::Txt => "kl_sort_txt",
                    _ => {
                        return Err(
                            "M2 codegen: সাজাও() শুধু 'সংখ্যা[]'/'দশমিক[]'/'লেখা[]'-এ সমর্থিত".into()
                        )
                    }
                };
                Ok(CVal::Arr(self.call_rt(b, rt, &[ptr]), elem_ty))
            }
            _ => Err("M2 codegen: সাজাও() একটি অ্যারে নেয়".into()),
        }
    }

    /// `যোগ_করো(arr, item)` — mutates an array lvalue via `kl_arr_push_grow`.
    /// Growth may `realloc`, so the returned pointer is written back to the
    /// local or container slot from which the array was read.
    fn lower_push(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 2 {
            return Err("M2 codegen: যোগ_করো() ঠিক দুইটি আর্গুমেন্ট নেয়".into());
        }
        let (elem_ty, arr_ptr, location) = self.lower_array_location(b, &args[0], env)?;
        let item = self.lower_expr_for_binding(b, &args[1], env)?;
        let item_ty = cval_ty(&item);
        if !matches!(elem_ty, Ty::Unknown | Ty::Err)
            && !matches!(item_ty, Ty::Unknown | Ty::Err)
            && !ty_contains_unknown(&elem_ty)
            && !ty_contains_unknown(&item_ty)
            && item_ty != elem_ty
        {
            return Err(format!("যোগ_করো()-এর উপাদানের টাইপ '{}' হওয়া দরকার (পাওয়া '{}')", elem_ty, item_ty));
        }
        let slot = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 0));
        let addr = b.ins().stack_addr(self.ptr_ty, slot, 0);
        self.store_cval(b, &item, addr, 0);
        let pushf = self.module.declare_func_in_func(self.arr_push_grow, b.func);
        let call = b.ins().call(pushf, &[arr_ptr, addr]);
        let new_ptr = b.inst_results(call)[0];
        match location {
            ArrayLocation::Local(var) => b.def_var(var, new_ptr),
            ArrayLocation::Slot(slot) => {
                b.ins().store(MemFlagsData::trusted(), new_ptr, slot, 0);
            }
        }
        Ok(CVal::Void)
    }

    fn lower_array_location(
        &mut self,
        b: &mut FunctionBuilder,
        target: &Expr,
        env: &mut Env,
    ) -> Result<(Ty, Value, ArrayLocation), String> {
        if let ExprKind::Ident(id) = &target.kind {
            let sym = env
                .lookup(&id.name)
                .ok_or_else(|| format!("অজানা ভ্যারিয়েবল '{}'", id.name))?;
            if let Ty::Arr(elem_ty) = sym.ty {
                return Ok((*elem_ty, b.use_var(sym.var), ArrayLocation::Local(sym.var)));
            }
            return Err("M2 codegen: যোগ_করো() একটি অ্যারে নেয়".into());
        }

        let (base, suffixes) = match &target.kind {
            ExprKind::Qualified { module, name } => (
                Expr {
                    kind: ExprKind::Ident(module.clone()),
                    pos: target.pos,
                },
                vec![Suffix::Field(name.clone())],
            ),
            ExprKind::Postfix(base, suffixes) => ((**base).clone(), suffixes.clone()),
            _ => {
                return Err(
                    "M2 codegen: যোগ_করো()-এর প্রথম আর্গুমেন্ট একটি পরিবর্তনযোগ্য অ্যারে হতে হবে".into(),
                )
            }
        };
        if suffixes.is_empty() || !suffixes.iter().all(is_access_suffix) {
            return Err(
                "M2 codegen: যোগ_করো()-এর প্রথম আর্গুমেন্ট একটি পরিবর্তনযোগ্য অ্যারে হতে হবে".into(),
            );
        }

        let mut current = self.lower_expr(b, &base, env)?;
        let root_map_var = match (&base.kind, &current) {
            (ExprKind::Ident(id), CVal::Map(..)) => env.lookup(&id.name).map(|sym| sym.var),
            _ => None,
        };
        let mut parent_slot = None;
        let mut final_slot = None;
        let mut final_ty = None;
        for (index, suffix) in suffixes.iter().enumerate() {
            let is_last = index + 1 == suffixes.len();
            let (slot, ty) = match (suffix, current.clone()) {
                (Suffix::Field(field), CVal::Struct(ptr, name)) => {
                    let layout = self
                        .structs
                        .get(&name)
                        .cloned()
                        .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                    let field_index = layout
                        .fields
                        .iter()
                        .position(|(field_name, _)| field_name == &field.name)
                        .ok_or_else(|| format!("'{}'-এ '{}' ফিল্ড নেই", name, field.name))?;
                    let offset = b.ins().iconst(self.ptr_ty, (8 + field_index * 8) as i64);
                    (
                        b.ins().iadd(ptr, offset),
                        layout.fields[field_index].1.clone(),
                    )
                }
                (Suffix::Index(ix, _), CVal::Arr(ptr, elem_ty)) => {
                    let ix = self.lower_expr_num(b, ix, env)?;
                    let get = self.module.declare_func_in_func(self.arr_get_ptr, b.func);
                    let call = b.ins().call(get, &[ptr, ix]);
                    let slot = b.inst_results(call)[0];
                    self.maybe_poll(b);
                    (slot, *elem_ty)
                }
                (Suffix::Index(ix, _), CVal::Map(ptr, _key_ty, val_ty)) => {
                    let key = self.lower_expr(b, ix, env)?;
                    let key_bits = self.map_key_bits(b, &key)?;
                    let slot = if is_last {
                        self.lower_map_set_slot(b, ptr, key_bits, parent_slot, root_map_var)?
                    } else {
                        self.lower_map_find_slot(b, ptr, key_bits)?
                    };
                    (slot, *val_ty)
                }
                (Suffix::TupleIndex(tuple_index, _), CVal::Tuple(ptr, items)) => {
                    let ty = items
                        .get(*tuple_index as usize)
                        .ok_or_else(|| format!("টাপল ইন্ডেক্স {} বাইরে", tuple_index))?
                        .clone();
                    let offset = b
                        .ins()
                        .iconst(self.ptr_ty, (8 + *tuple_index as usize * 8) as i64);
                    (b.ins().iadd(ptr, offset), ty)
                }
                (Suffix::TupleIndex(tuple_index, _), CVal::Struct(ptr, name)) => {
                    let layout = self
                        .structs
                        .get(&name)
                        .cloned()
                        .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                    let ty = layout
                        .fields
                        .get(*tuple_index as usize)
                        .ok_or_else(|| format!("টাপল ইন্ডেক্স {} বাইরে", tuple_index))?
                        .1
                        .clone();
                    let offset = b
                        .ins()
                        .iconst(self.ptr_ty, (8 + *tuple_index as usize * 8) as i64);
                    (b.ins().iadd(ptr, offset), ty)
                }
                (Suffix::Field(_), _) => {
                    return Err("M2 codegen: '.' শুধু struct-এ ব্যবহার করা যায়".into())
                }
                (Suffix::Index(..), _) => {
                    return Err("M2 codegen: '[]' শুধু array বা ম্যাপে ব্যবহার করা যায়".into())
                }
                (Suffix::TupleIndex(..), _) => {
                    return Err("M2 codegen: tuple index শুধু tuple-এ ব্যবহার করা যায়".into())
                }
                (Suffix::Call(..), _) => unreachable!("filtered out by is_access_suffix"),
            };
            if is_last {
                final_slot = Some(slot);
                final_ty = Some(ty);
            } else {
                current = self.load_cval(b, &ty, slot, 0);
                parent_slot = Some(slot);
            }
        }

        let ty = final_ty.ok_or("যোগ_করো()-এর প্রথম আর্গুমেন্ট একটি অ্যারে হতে হবে")?;
        let Ty::Arr(elem_ty) = ty else {
            return Err("M2 codegen: যোগ_করো() একটি অ্যারে নেয়".into());
        };
        let slot = final_slot.expect("non-empty suffix list has a final slot");
        let arr_ptr = cval_value(&self.load_cval(b, &Ty::Arr(elem_ty.clone()), slot, 0));
        Ok((*elem_ty, arr_ptr, ArrayLocation::Slot(slot)))
    }

    fn lower_to_text(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 1 {
            return Err("M2 codegen: লেখায়() ঠিক একটি আর্গুমেন্ট নেয়".into());
        }
        let v = self.lower_expr(b, &args[0], env)?;
        match v {
            CVal::Num(x) => {
                let f = self.module.declare_func_in_func(self.num_to_text, b.func);
                let call = b.ins().call(f, &[x]);
                Ok(CVal::Txt(b.inst_results(call)[0]))
            }
            CVal::Dec(x) => Ok(CVal::Txt(self.call_rt(b, "kl_dec_to_text", &[x]))),
            CVal::Bool(x) => Ok(CVal::Txt(self.call_rt(b, "kl_bool_to_text", &[x]))),
            CVal::Ch(x) => Ok(CVal::Txt(self.call_rt(b, "kl_char_to_text", &[x]))),
            _ => Err("M3 codegen: লেখায়() এখনো শুধু 'সংখ্যা'/'দশমিক'/'বুলিয়ান'-এ সমর্থিত".into()),
        }
    }

    /// `সংখ্যায়`/`দশমিকে` — `লেখায়`'s inverse. `want_dec` picks which.
    fn lower_parse(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
        want_dec: bool,
    ) -> Result<CVal, String> {
        if args.len() != 1 {
            return Err("M2 codegen: সংখ্যায়()/দশমিকে() ঠিক একটি আর্গুমেন্ট নেয়".into());
        }
        let t = self.lower_expr_txt(b, &args[0], env)?;
        if want_dec {
            Ok(CVal::Dec(self.call_rt(b, "kl_parse_dec", &[t])))
        } else {
            Ok(CVal::Num(self.call_rt(b, "kl_parse_num", &[t])))
        }
    }

    fn lower_share(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 1 {
            return Err("M2 codegen: শেয়ার_করো() ঠিক একটি আর্গুমেন্ট নেয়".into());
        }
        let v = self.lower_expr_for_binding(b, &args[0], env)?;
        let inner_ty = cval_ty(&v);
        let drop_addr = self.drop_addr_for(b, &inner_ty)?;
        let size_c = b.ins().iconst(types::I64, 8);
        let newf = self.module.declare_func_in_func(self.shared_new, b.func);
        let call = b.ins().call(newf, &[size_c, drop_addr]);
        let box_ptr = b.inst_results(call)[0];
        let pf = self
            .module
            .declare_func_in_func(self.shared_payload_ptr, b.func);
        let pcall = b.ins().call(pf, &[box_ptr]);
        let payload_addr = b.inst_results(pcall)[0];
        b.ins()
            .store(MemFlagsData::trusted(), cval_value(&v), payload_addr, 0);
        Ok(CVal::Shared(box_ptr, Box::new(inner_ty)))
    }

    /// `মান(cell)` — reads a `শেয়ার T` cell's current payload.
    ///
    /// Owning payload types are incref'd on the way out: the cell keeps its
    /// own reference, and the caller now holds an independent one, exactly
    /// as reading a struct field or array element does elsewhere in this
    /// backend.
    fn lower_shared_get(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 1 {
            return Err(format!(
                "M2 codegen: 'মান' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                args.len()
            ));
        }
        let cell = self.lower_expr(b, &args[0], env)?;
        let CVal::Shared(box_ptr, inner_ty) = cell else {
            return Err("M2 codegen: 'মান' 'শেয়ার' মান নেয়".into());
        };
        let pf = self
            .module
            .declare_func_in_func(self.shared_payload_ptr, b.func);
        let call = b.ins().call(pf, &[box_ptr]);
        let payload_addr = b.inst_results(call)[0];
        let v = self.load_cval(b, &inner_ty, payload_addr, 0);
        if is_owning(&inner_ty) {
            self.emit_incref(b, cval_value(&v));
        }
        Ok(v)
    }

    /// `বসাও(cell, v)` — overwrites a `শেয়ার T` cell's payload with `v`.
    ///
    /// The old payload is decref'd before being overwritten, and `v` is
    /// incref'd only when it names an existing binding (`lower_expr_for_binding`,
    /// the same rule `ধরি x = y` uses) — a freshly-constructed value moves in
    /// at its already-correct refcount of one.
    fn lower_shared_set(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 2 {
            return Err(format!(
                "M2 codegen: 'বসাও' ২টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                args.len()
            ));
        }
        let cell = self.lower_expr(b, &args[0], env)?;
        let CVal::Shared(box_ptr, inner_ty) = cell else {
            return Err("M2 codegen: 'বসাও'-এর প্রথম আর্গুমেন্ট 'শেয়ার' হতে হবে".into());
        };
        let new_v = self.lower_expr_for_binding(b, &args[1], env)?;
        let pf = self
            .module
            .declare_func_in_func(self.shared_payload_ptr, b.func);
        let call = b.ins().call(pf, &[box_ptr]);
        let payload_addr = b.inst_results(call)[0];
        if is_owning(&inner_ty) {
            let old = self.load_cval(b, &inner_ty, payload_addr, 0);
            self.emit_decref(b, &inner_ty, cval_value(&old))?;
        }
        self.store_cval(b, &new_v, payload_addr, 0);
        Ok(CVal::Void)
    }

    fn lower_struct_new(
        &mut self,
        b: &mut FunctionBuilder,
        name: &str,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        let layout = self
            .structs
            .get(name)
            .cloned()
            .ok_or_else(|| format!("অজানা struct '{}'", name))?;
        if args.len() != layout.fields.len() {
            return Err(format!(
                "M2 codegen: '{}' গঠনকারীতে {}টি আর্গুমেন্ট দরকার",
                name,
                layout.fields.len()
            ));
        }
        let fc_const = b.ins().iconst(types::I64, layout.fields.len() as i64);
        let newf = self.module.declare_func_in_func(self.struct_new, b.func);
        let call = b.ins().call(newf, &[fc_const]);
        let ptr = b.inst_results(call)[0];
        for (idx, arg) in args.iter().enumerate() {
            let v = self.lower_expr_for_binding(b, arg, env)?;
            let offset = (8 + idx * 8) as i32;
            self.store_cval(b, &v, ptr, offset);
        }
        Ok(CVal::Struct(ptr, name.to_string()))
    }

    fn find_enum_variant(&self, variant_name: &str) -> Option<(String, EnumVariantLayout)> {
        self.enums.iter().find_map(|(enum_name, layout)| {
            layout
                .variants
                .iter()
                .find(|variant| variant.name == variant_name)
                .cloned()
                .map(|variant| (enum_name.clone(), variant))
        })
    }

    fn lower_enum_new(
        &mut self,
        b: &mut FunctionBuilder,
        enum_name: &str,
        variant: &EnumVariantLayout,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        let layout = self
            .enums
            .get(enum_name)
            .cloned()
            .ok_or_else(|| format!("অজানা enum '{}'", enum_name))?;
        if args.len() != variant.payload.len() {
            return Err(format!(
                "'{}' ভ্যারিয়েন্টে {}টি আর্গুমেন্ট দরকার",
                variant.name,
                variant.payload.len()
            ));
        }
        let field_count = b.ins().iconst(types::I64, (layout.max_payload + 1) as i64);
        let newf = self.module.declare_func_in_func(self.struct_new, b.func);
        let call = b.ins().call(newf, &[field_count]);
        let ptr = b.inst_results(call)[0];
        let tag = b.ins().iconst(types::I64, variant.tag);
        b.ins().store(MemFlagsData::trusted(), tag, ptr, 8);
        for (index, (arg, expected_ty)) in args.iter().zip(&variant.payload).enumerate() {
            self.ensure_type_layouts(expected_ty)?;
            let value = self.lower_expr_for_binding(b, arg, env)?;
            let actual_ty = cval_ty(&value);
            // Only enforce on simple scalar mismatches. Container/enum/shared
            // payloads are already validated by sema; the self-hosted sources
            // model `শেয়ার_করো_টাইপ` as an identity that leaves the wrapper in
            // the type, so strict comparison here rejects valid programs.
            if is_simple_scalar(expected_ty)
                && is_simple_scalar(&actual_ty)
                && !ty_compatible(expected_ty, &actual_ty)
            {
                return Err(format!(
                    "'{}' ভ্যারিয়েন্টের {} নম্বর আর্গুমেন্টের টাইপ মেলে না (expected {:?}, got {:?})",
                    variant.name,
                    index + 1,
                    expected_ty,
                    actual_ty
                ));
            }
            self.store_cval(b, &value, ptr, (16 + index * 8) as i32);
        }
        Ok(CVal::Enum(ptr, enum_name.to_string(), Vec::new()))
    }

    fn apply_field(
        &mut self,
        b: &mut FunctionBuilder,
        bv: CVal,
        fld: &Ident,
    ) -> Result<CVal, String> {
        let (ptr, name) = match bv {
            CVal::Struct(p, n) => (p, n),
            _ => return Err("M2 codegen: '.' শুধু struct-এ ব্যবহার করা যায়".into()),
        };
        let layout = self
            .structs
            .get(&name)
            .cloned()
            .ok_or_else(|| format!("অজানা struct '{}'", name))?;
        let idx = layout
            .fields
            .iter()
            .position(|(fname, _)| fname == &fld.name)
            .ok_or_else(|| format!("'{}'-এ '{}' ফিল্ড নেই", name, fld.name))?;
        let fty = layout.fields[idx].1.clone();
        let offset = (8 + idx * 8) as i32;
        Ok(self.load_cval(b, &fty, ptr, offset))
    }

    /// Applies one `[...]` suffix to an already-lowered base value. Called
    /// once per suffix from the `Postfix` chain-fold above (`arr[i]`,
    /// `ম্যাট্রিক্স[i][j]`, ...) — the base is only ever lowered from its
    /// `Expr` once, up front; each subsequent `[...]`/`.field` folds the
    /// previous step's `CVal` forward instead of re-lowering an intermediate
    /// `Expr`.
    fn apply_index(
        &mut self,
        b: &mut FunctionBuilder,
        bv: CVal,
        ix: &Expr,
        env: &mut Env,
    ) -> Result<CVal, String> {
        match bv {
            CVal::Arr(ptr, elem_ty) => {
                let idx_val = self.lower_expr_num(b, ix, env)?;
                let f = self.module.declare_func_in_func(self.arr_get_ptr, b.func);
                let call = b.ins().call(f, &[ptr, idx_val]);
                let addr = b.inst_results(call)[0];
                // Out of range is catchable, and `kl_arr_get_ptr` answers a
                // failed lookup with an inert slot. Poll before loading from
                // it. (This one is reached through a named `FuncId` rather
                // than `rt`, so `call_rt`'s own poll does not apply.)
                self.maybe_poll(b);
                Ok(self.load_cval(b, &elem_ty, addr, 0))
            }
            CVal::Txt(ptr) => {
                let idx = self.lower_expr_num(b, ix, env)?;
                Ok(CVal::Ch(self.call_rt(b, "kl_str_char_at", &[ptr, idx])))
            }
            CVal::Map(map_ptr, _key_ty, val_ty) => {
                let kv = self.lower_expr(b, ix, env)?;
                let key_bits = self.map_key_bits(b, &kv)?;
                let slot = self.call_rt(b, "kl_map_find", &[map_ptr, key_bits]);
                let zero = b.ins().iconst(self.ptr_ty, 0);
                let found = b.ins().icmp(IntCC::NotEqual, slot, zero);
                // A missing key is catchable, so the failure path has to
                // rejoin rather than trap: it reports the error and merges
                // with the inert scratch slot, which the poll after this
                // statement discards before anything can read it.
                let ok_blk = b.create_block();
                let bad_blk = b.create_block();
                let merge_blk = b.create_block();
                b.append_block_param(merge_blk, self.ptr_ty);
                b.ins().brif(found, ok_blk, &[], bad_blk, &[]);

                b.switch_to_block(bad_blk);
                b.seal_block(bad_blk);
                self.call_rt_void(b, "kl_map_missing_key", &[]);
                let scratch = self.call_rt(b, "kl_err_scratch", &[]);
                b.ins().jump(merge_blk, &[BlockArg::Value(scratch)]);

                b.switch_to_block(ok_blk);
                b.seal_block(ok_blk);
                b.ins().jump(merge_blk, &[BlockArg::Value(slot)]);

                b.switch_to_block(merge_blk);
                b.seal_block(merge_blk);
                let slot = b.block_params(merge_blk)[0];
                Ok(self.load_cval(b, &val_ty, slot, 0))
            }
            _ => Err("M3 codegen: '[]' শুধু array/map-এ ব্যবহার করা যায়".into()),
        }
    }

    /// Applies one `.N` tuple index suffix to an already-lowered base value.
    fn apply_tuple_index(
        &mut self,
        b: &mut FunctionBuilder,
        bv: CVal,
        idx: u32,
        _env: &mut Env,
    ) -> Result<CVal, String> {
        match bv {
            CVal::Tuple(ptr, items) => {
                let ty = items
                    .get(idx as usize)
                    .ok_or_else(|| format!("টাপল ইন্ডেক্স {} বাইরে", idx))?
                    .clone();
                self.ensure_type_layouts(&ty)?;
                Ok(self.load_cval(b, &ty, ptr, (8 + idx as usize * 8) as i32))
            }
            CVal::Struct(ptr, name) => {
                // For tuple structs, we can use the same logic as field access
                // by index. We need to know if this is a tuple type.
                let layout = self
                    .structs
                    .get(&name)
                    .cloned()
                    .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                if (idx as usize) < layout.fields.len() {
                    let fty = layout.fields[idx as usize].1.clone();
                    let offset = (8 + idx as usize * 8) as i32;
                    Ok(self.load_cval(b, &fty, ptr, offset))
                } else {
                    Err(format!("টাপল ইন্ডেক্স {} বাইরে", idx))
                }
            }
            _ => Err("M3 codegen: টাপল ইন্ডেক্স শুধু struct-এ ব্যবহার করা যায়".into()),
        }
    }

    fn lower_print_cval(&mut self, b: &mut FunctionBuilder, v: CVal) -> Result<CVal, String> {
        match v {
            CVal::Num(val) => {
                let f = self.module.declare_func_in_func(self.print_num, b.func);
                b.ins().call(f, &[val]);
            }
            CVal::Bool(val) => {
                let f = self.module.declare_func_in_func(self.print_bool, b.func);
                b.ins().call(f, &[val]);
            }
            CVal::Ch(val) => {
                let f = self.module.declare_func_in_func(self.print_text, b.func);
                b.ins().call(f, &[val]);
            }
            CVal::Func(_, _, _, _) => return Err("M3 codegen: ফাংশনটি প্রিন্ট করা যায় না".into()),
            CVal::Txt(p) => {
                let f = self.module.declare_func_in_func(self.print_text, b.func);
                b.ins().call(f, &[p]);
            }
            CVal::Shared(ptr, inner_ty) => {
                let pf = self
                    .module
                    .declare_func_in_func(self.shared_payload_ptr, b.func);
                let call = b.ins().call(pf, &[ptr]);
                let payload_addr = b.inst_results(call)[0];
                let inner = self.load_cval(b, &inner_ty, payload_addr, 0);
                return self.lower_print_cval(b, inner);
            }
            CVal::Dec(val) => {
                let txt = self.call_rt(b, "kl_dec_to_text", &[val]);
                let f = self.module.declare_func_in_func(self.print_text, b.func);
                b.ins().call(f, &[txt]);
            }
            v @ (CVal::Arr(..)
            | CVal::Tuple(..)
            | CVal::Struct(..)
            | CVal::Enum(..)
            | CVal::Map(..)) => {
                let txt = self.lower_to_display_text(b, v)?;
                let f = self.module.declare_func_in_func(self.print_text, b.func);
                b.ins().call(f, &[txt]);
            }
            CVal::Void => return Err("M3 codegen: ফাঁকা মান প্রিন্ট করা যায় না".into()),
        }
        Ok(CVal::Void)
    }

    /// Renders `v` as a `kl_str`, the way `লেখো` displays it — matching the
    /// interpreter's `Display for Value`: `[e, e, ...]` for arrays,
    /// `(e, e, ...)` for tuples, `{"key": v, ...}` for structs and maps (a struct's fields are
    /// rendered exactly like a map's entries, because the interpreter's own
    /// struct values *are* maps — there is no separate struct representation
    /// there), and no added quoting for `লেখা` at any nesting depth.
    ///
    /// Struct fields are enumerated at compile time (a fixed, known list),
    /// so that case unrolls directly. Arrays and maps have a runtime-only
    /// length, so those two build their text through an actual Cranelift
    /// loop — see `lower_arr_display_text`/`lower_map_display_text`.
    ///
    /// Each intermediate `kl_str_concat` result is left un-decref'd once
    /// consumed into the next concatenation — a deliberate leak, not an
    /// oversight, matching this backend's existing rule for scope-exit
    /// decref (see `lower_try_catch`'s doc comment): correctness first,
    /// full temporary-string hygiene is future work.
    fn lower_to_display_text(&mut self, b: &mut FunctionBuilder, v: CVal) -> Result<Value, String> {
        Ok(match v {
            CVal::Num(x) => {
                let f = self.module.declare_func_in_func(self.num_to_text, b.func);
                let call = b.ins().call(f, &[x]);
                b.inst_results(call)[0]
            }
            CVal::Dec(x) => self.call_rt(b, "kl_dec_to_text", &[x]),
            CVal::Bool(x) => self.call_rt(b, "kl_bool_to_text", &[x]),
            CVal::Ch(x) => self.call_rt(b, "kl_char_to_text", &[x]),
            CVal::Txt(p) => p,
            CVal::Func(_, _, _, _) => return Err("M3 codegen: ফাংশনটি প্রিন্ট করা যায় না".into()),
            CVal::Shared(ptr, inner_ty) => {
                let pf = self
                    .module
                    .declare_func_in_func(self.shared_payload_ptr, b.func);
                let call = b.ins().call(pf, &[ptr]);
                let payload_addr = b.inst_results(call)[0];
                let inner = self.load_cval(b, &inner_ty, payload_addr, 0);
                self.lower_to_display_text(b, inner)?
            }
            CVal::Tuple(ptr, items) => self.lower_tuple_display_text(b, ptr, &items)?,
            CVal::Struct(ptr, name) => self.lower_struct_display_text(b, ptr, &name)?,
            CVal::Enum(ptr, name, _) => self.lower_enum_display_text(b, ptr, &name)?,
            CVal::Arr(ptr, elem_ty) => self.lower_arr_display_text(b, ptr, &elem_ty)?,
            CVal::Map(ptr, key_ty, val_ty) => {
                self.lower_map_display_text(b, ptr, &key_ty, &val_ty)?
            }
            CVal::Void => return Err("M3 codegen: ফাঁকা মান প্রিন্ট করা যায় না".into()),
        })
    }

    fn lit_str(&mut self, b: &mut FunctionBuilder, s: &str) -> Result<Value, String> {
        Ok(cval_value(&self.make_str(b, s.as_bytes())?))
    }

    fn lower_struct_display_text(
        &mut self,
        b: &mut FunctionBuilder,
        ptr: Value,
        name: &str,
    ) -> Result<Value, String> {
        let layout = self
            .structs
            .get(name)
            .cloned()
            .ok_or_else(|| format!("অজানা struct '{}'", name))?;
        let mut acc = self.lit_str(b, "{")?;
        for (i, (fname, fty)) in layout.fields.iter().enumerate() {
            if i > 0 {
                let sep = self.lit_str(b, ", ")?;
                acc = self.call_rt(b, "kl_str_concat", &[acc, sep]);
            }
            let key = self.lit_str(b, &format!("\"{}\": ", fname))?;
            acc = self.call_rt(b, "kl_str_concat", &[acc, key]);
            let offset = (8 + i * 8) as i32;
            let fval = self.load_cval(b, fty, ptr, offset);
            let disp = self.lower_to_display_text(b, fval)?;
            acc = self.call_rt(b, "kl_str_concat", &[acc, disp]);
        }
        let close = self.lit_str(b, "}")?;
        Ok(self.call_rt(b, "kl_str_concat", &[acc, close]))
    }

    fn lower_enum_display_text(
        &mut self,
        b: &mut FunctionBuilder,
        ptr: Value,
        name: &str,
    ) -> Result<Value, String> {
        let layout = self
            .enums
            .get(name)
            .cloned()
            .ok_or_else(|| format!("অজানা enum '{}'", name))?;
        let tag = b.ins().load(types::I64, MemFlagsData::trusted(), ptr, 8);
        let result_slot =
            b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 0));
        let merge = b.create_block();

        for variant in &layout.variants {
            let arm = b.create_block();
            let next = b.create_block();
            let expected = b.ins().iconst(types::I64, variant.tag);
            let matches = b.ins().icmp(IntCC::Equal, tag, expected);
            b.ins().brif(matches, arm, &[], next, &[]);

            b.switch_to_block(arm);
            b.seal_block(arm);
            let mut display = self.lit_str(b, &variant.name)?;
            if !variant.payload.is_empty() {
                let open = self.lit_str(b, "(")?;
                display = self.call_rt(b, "kl_str_concat", &[display, open]);
                for (index, ty) in variant.payload.iter().enumerate() {
                    if index > 0 {
                        let separator = self.lit_str(b, ", ")?;
                        display = self.call_rt(b, "kl_str_concat", &[display, separator]);
                    }
                    let value = self.load_cval(b, ty, ptr, (16 + index * 8) as i32);
                    let value_display = self.lower_to_display_text(b, value)?;
                    display = self.call_rt(b, "kl_str_concat", &[display, value_display]);
                }
                let close = self.lit_str(b, ")")?;
                display = self.call_rt(b, "kl_str_concat", &[display, close]);
            }
            let result_addr = b.ins().stack_addr(self.ptr_ty, result_slot, 0);
            b.ins()
                .store(MemFlagsData::trusted(), display, result_addr, 0);
            b.ins().jump(merge, &[]);

            b.switch_to_block(next);
            b.seal_block(next);
        }

        self.call_rt_void(b, "kl_match_fail", &[]);
        let invalid = b.ins().iconst(self.ptr_ty, 0);
        let result_addr = b.ins().stack_addr(self.ptr_ty, result_slot, 0);
        b.ins()
            .store(MemFlagsData::trusted(), invalid, result_addr, 0);
        b.ins().jump(merge, &[]);

        b.switch_to_block(merge);
        b.seal_block(merge);
        let result_addr = b.ins().stack_addr(self.ptr_ty, result_slot, 0);
        Ok(b.ins()
            .load(self.ptr_ty, MemFlagsData::trusted(), result_addr, 0))
    }

    fn lower_tuple_display_text(
        &mut self,
        b: &mut FunctionBuilder,
        ptr: Value,
        items: &[Ty],
    ) -> Result<Value, String> {
        let mut acc = self.lit_str(b, "(")?;
        for (idx, ty) in items.iter().enumerate() {
            if idx > 0 {
                let sep = self.lit_str(b, ", ")?;
                acc = self.call_rt(b, "kl_str_concat", &[acc, sep]);
            }
            let val = self.load_cval(b, ty, ptr, (8 + idx * 8) as i32);
            let display = self.lower_to_display_text(b, val)?;
            acc = self.call_rt(b, "kl_str_concat", &[acc, display]);
        }
        let close = self.lit_str(b, ")")?;
        Ok(self.call_rt(b, "kl_str_concat", &[acc, close]))
    }

    /// Shared skeleton for `[e, e, ...]`/`{k: v, ...}`: a Cranelift loop from
    /// `0` to a runtime length, threading a `kl_str` accumulator through a
    /// `Variable` (the same pattern `lower_foreach` uses for its index) and
    /// appending a `", "` separator before every element but the first.
    /// `build_one` lowers one index into that element's display text.
    fn lower_joined_display_text(
        &mut self,
        b: &mut FunctionBuilder,
        len: Value,
        open: &str,
        close: &str,
        mut build_one: impl FnMut(&mut Self, &mut FunctionBuilder, Value) -> Result<Value, String>,
    ) -> Result<Value, String> {
        let acc_var = b.declare_var(self.ptr_ty);
        let open_v = self.lit_str(b, open)?;
        b.def_var(acc_var, open_v);

        let idx_var = b.declare_var(types::I64);
        let zero = b.ins().iconst(types::I64, 0);
        b.def_var(idx_var, zero);

        let header = b.create_block();
        let body_blk = b.create_block();
        let incr_blk = b.create_block();
        let merge = b.create_block();
        b.ins().jump(header, &[]);

        b.switch_to_block(header);
        let cur = b.use_var(idx_var);
        let cond = b.ins().icmp(IntCC::SignedLessThan, cur, len);
        b.ins().brif(cond, body_blk, &[], merge, &[]);

        b.switch_to_block(body_blk);
        b.seal_block(body_blk);
        let idx_for_sep = b.use_var(idx_var);
        let is_first = b.ins().icmp_imm_s(IntCC::Equal, idx_for_sep, 0);
        let sep_blk = b.create_block();
        let after_sep_blk = b.create_block();
        b.ins().brif(is_first, after_sep_blk, &[], sep_blk, &[]);
        b.switch_to_block(sep_blk);
        b.seal_block(sep_blk);
        let acc_before_sep = b.use_var(acc_var);
        let sep_v = self.lit_str(b, ", ")?;
        let with_sep = self.call_rt(b, "kl_str_concat", &[acc_before_sep, sep_v]);
        b.def_var(acc_var, with_sep);
        b.ins().jump(after_sep_blk, &[]);
        b.switch_to_block(after_sep_blk);
        b.seal_block(after_sep_blk);

        let idx_for_elem = b.use_var(idx_var);
        let elem_text = build_one(self, b, idx_for_elem)?;
        let acc_before_elem = b.use_var(acc_var);
        let appended = self.call_rt(b, "kl_str_concat", &[acc_before_elem, elem_text]);
        b.def_var(acc_var, appended);
        b.ins().jump(incr_blk, &[]);

        b.switch_to_block(incr_blk);
        b.seal_block(incr_blk);
        let cur2 = b.use_var(idx_var);
        let one = b.ins().iconst(types::I64, 1);
        let next = b.ins().iadd(cur2, one);
        b.def_var(idx_var, next);
        b.ins().jump(header, &[]);
        b.seal_block(header);

        b.switch_to_block(merge);
        b.seal_block(merge);
        let final_acc = b.use_var(acc_var);
        let close_v = self.lit_str(b, close)?;
        Ok(self.call_rt(b, "kl_str_concat", &[final_acc, close_v]))
    }

    fn lower_arr_display_text(
        &mut self,
        b: &mut FunctionBuilder,
        arr_ptr: Value,
        elem_ty: &Ty,
    ) -> Result<Value, String> {
        let lenf = self.module.declare_func_in_func(self.arr_len, b.func);
        let lencall = b.ins().call(lenf, &[arr_ptr]);
        let len_val = b.inst_results(lencall)[0];
        let elem_ty = elem_ty.clone();
        self.lower_joined_display_text(b, len_val, "[", "]", move |gen, b, idx| {
            let getf = gen.module.declare_func_in_func(gen.arr_get_ptr, b.func);
            let getcall = b.ins().call(getf, &[arr_ptr, idx]);
            let elem_addr = b.inst_results(getcall)[0];
            let elem_cval = gen.load_cval(b, &elem_ty, elem_addr, 0);
            gen.lower_to_display_text(b, elem_cval)
        })
    }

    fn lower_map_display_text(
        &mut self,
        b: &mut FunctionBuilder,
        map_ptr: Value,
        key_ty: &Ty,
        val_ty: &Ty,
    ) -> Result<Value, String> {
        let len_val = self.call_rt(b, "kl_map_len", &[map_ptr]);
        let key_ty = key_ty.clone();
        let val_ty = val_ty.clone();
        self.lower_joined_display_text(b, len_val, "{", "}", move |gen, b, idx| {
            let key_bits = gen.call_rt(b, "kl_map_entry_key", &[map_ptr, idx]);
            let key_cval = match &key_ty {
                Ty::Num => CVal::Num(key_bits),
                _ => CVal::Txt(key_bits),
            };
            let key_disp = gen.lower_to_display_text(b, key_cval)?;
            let quote = gen.lit_str(b, "\"")?;
            let qk1 = gen.call_rt(b, "kl_str_concat", &[quote, key_disp]);
            let qk2 = gen.call_rt(b, "kl_str_concat", &[qk1, quote]);
            let colon = gen.lit_str(b, ": ")?;
            let with_colon = gen.call_rt(b, "kl_str_concat", &[qk2, colon]);

            let val_addr = gen.call_rt(b, "kl_map_entry_val_ptr", &[map_ptr, idx]);
            let val_cval = gen.load_cval(b, &val_ty, val_addr, 0);
            let val_disp = gen.lower_to_display_text(b, val_cval)?;
            Ok(gen.call_rt(b, "kl_str_concat", &[with_colon, val_disp]))
        })
    }

    fn lower_print(
        &mut self,
        b: &mut FunctionBuilder,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        if args.len() != 1 {
            return Err("M2 codegen: লেখো() ঠিক একটি আর্গুমেন্ট নেয়".into());
        }
        let v = self.lower_expr(b, &args[0], env)?;
        self.lower_print_cval(b, v)
    }

    fn lower_call(
        &mut self,
        b: &mut FunctionBuilder,
        name: &str,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        let info = self
            .funcs
            .get(name)
            .cloned()
            .ok_or_else(|| format!("অজানা ফাংশন '{}'", name))?;
        let mut cargs: Vec<Value> = Vec::new();
        let mut carg_tys: Vec<Ty> = Vec::new();
        for a in args {
            let v = self.lower_expr_for_binding(b, a, env)?;
            carg_tys.push(cval_ty(&v));
            cargs.push(cval_value(&v));
        }
        // For generic functions whose return type is a type parameter (Unknown),
        // infer the concrete result type from the arguments (the last argument
        // carries the type parameter's concrete binding in most helpers).
        let ret_ty = if matches!(info.ret, Ty::Unknown | Ty::Err) {
            carg_tys
                .iter()
                .rev()
                .find(|t| !matches!(t, Ty::Unknown | Ty::Err))
                .cloned()
                .unwrap_or(Ty::Unknown)
        } else {
            info.ret.clone()
        };
        if info.is_extern {
            let local = self.module.declare_func_in_func(info.id, b.func);
            let call = b.ins().call(local, &cargs);
            let results = b.inst_results(call).to_vec();
            return Ok(match &ret_ty {
                Ty::Null => CVal::Void,
                other => self.wrap_cval(other, results[0]),
            });
        }
        let mut sig = self.make_signature(&info.params, &info.ret)?;
        if info.free_vars.is_empty() {
            cargs.push(b.ins().iconst(self.ptr_ty, 0));
        } else {
            let closure_env = self.capture_closure_env(b, &info.free_vars, env)?;
            cargs.push(closure_env);
        }
        sig.params.push(AbiParam::new(self.ptr_ty));
        let sig_ref = b.func.import_signature(sig);
        let local = self.module.declare_func_in_func(info.id, b.func);
        let func_ptr = b.ins().func_addr(self.ptr_ty, local);
        let call = b.ins().call_indirect(sig_ref, func_ptr, &cargs);
        let results = b.inst_results(call).to_vec();
        Ok(match &ret_ty {
            Ty::Null => CVal::Void,
            other => self.wrap_cval(other, results[0]),
        })
    }

    /// Calls a first-class function value using its captured environment.
    fn lower_call_first_class(
        &mut self,
        b: &mut FunctionBuilder,
        func_val: CVal,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        let (func_ptr, func_ty, env_ptr, free_vars) = match func_val {
            CVal::Func(ptr, ty, env, free_vars) => (ptr, *ty, env, free_vars),
            _ => return Err("M8 codegen: first-class function value required".into()),
        };
        let actual_func_ptr = self.call_rt(b, "kl_closure_get_func", &[func_ptr]);
        let actual_env_ptr = self.call_rt(b, "kl_closure_get_env", &[func_ptr]);
        let actual_env_ptr = if env_ptr.is_some() {
            env_ptr.unwrap()
        } else {
            actual_env_ptr
        };
        let _ = free_vars;

        let Ty::Func(_, ret_ty) = func_ty else {
            return Err("M8 codegen: function type required".into());
        };

        let mut cargs: Vec<Value> = Vec::new();
        let mut arg_types: Vec<Ty> = Vec::new();
        for a in args {
            let v = self.lower_expr_for_binding(b, a, env)?;
            arg_types.push(cval_ty(&v));
            cargs.push(cval_value(&v));
        }
        cargs.push(actual_env_ptr);

        // Create signature for indirect call
        let mut sig = self.make_signature(&arg_types, &ret_ty)?;
        sig.params.push(AbiParam::new(self.ptr_ty));
        let sig_ref = b.func.import_signature(sig);

        // Direct call to function pointer
        let call = b.ins().call_indirect(sig_ref, actual_func_ptr, &cargs);
        let results = b.inst_results(call).to_vec();
        Ok(match *ret_ty {
            Ty::Null => CVal::Void,
            other => self.wrap_cval(&other, results[0]),
        })
    }

    fn lower_match(
        &mut self,
        b: &mut FunctionBuilder,
        m: &MatchExpr,
        env: &mut Env,
    ) -> Result<CVal, String> {
        let scrutinee = self.lower_expr_for_binding(b, &m.scrutinee, env)?;
        let (ptr, enum_name, enum_args) = match scrutinee {
            CVal::Enum(ptr, name, args) => (ptr, name, args),
            other => {
                return Err(format!(
                    "'মিলাও'-এর স্ক্রুটিনি একটি enum মান হতে হবে (got {:?} at {}:{})",
                    cval_ty(&other),
                    m.scrutinee.pos.line,
                    m.scrutinee.pos.col
                ))
            }
        };
        let layout = self
            .enums
            .get(&enum_name)
            .cloned()
            .ok_or_else(|| format!("অজানা enum '{}'", enum_name))?;
        if m.arms.is_empty() {
            return Err("'মিলাও'-এ অন্তত একটি শাখা থাকতে হবে".into());
        }

        let tag = b.ins().load(types::I64, MemFlagsData::trusted(), ptr, 8);
        let result_slot =
            b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 0));
        let merge = b.create_block();
        let mut result_ty: Option<Ty> = None;
        let mut has_wildcard = false;
        // If the enum has generic (Unknown) payload types, match arm result
        // types can't be strictly compared — the concrete type argument is
        // unknown at codegen time.
        let has_unknown_payload = layout
            .variants
            .iter()
            .any(|v| v.payload.iter().any(|t| matches!(t, Ty::Unknown | Ty::Err)));

        for arm in &m.arms {
            let (variant, binds, wildcard) = match &arm.pattern {
                Pattern::Variant { name, binds, .. } => {
                    let variant = layout
                        .variants
                        .iter()
                        .find(|variant| variant.name == name.name)
                        .cloned()
                        .ok_or_else(|| {
                            format!("'{}' enum-এ '{}' ভ্যারিয়েন্ট নেই", enum_name, name.name)
                        })?;
                    (Some(variant), binds.as_slice(), false)
                }
                Pattern::Qualified { variant, binds, .. } => {
                    let variant = layout
                        .variants
                        .iter()
                        .find(|item| item.name == variant.name)
                        .cloned()
                        .ok_or_else(|| {
                            format!("'{}' enum-এ '{}' ভ্যারিয়েন্ট নেই", enum_name, variant.name)
                        })?;
                    (Some(variant), binds.as_slice(), false)
                }
                Pattern::Wildcard(_) => {
                    has_wildcard = true;
                    (None, &[] as &[Ident], true)
                }
                Pattern::Tuple(_, _) | Pattern::Literal(_, _) => {
                    return Err("'মিলাও'-এর এই প্যাটার্ন নেটিভ enum ম্যাচে সমর্থিত নয়".into());
                }
            };

            if let Some(variant) = &variant {
                if binds.len() != variant.payload.len() {
                    return Err(format!(
                        "'{}' প্যাটার্নে {}টি বাইন্ডিং দরকার",
                        variant.name,
                        variant.payload.len()
                    ));
                }
            }

            let arm_block = b.create_block();
            if wildcard {
                b.ins().jump(arm_block, &[]);
            } else {
                let next_test = b.create_block();
                let expected = b.ins().iconst(types::I64, variant.as_ref().unwrap().tag);
                let matches = b.ins().icmp(IntCC::Equal, tag, expected);
                b.ins().brif(matches, arm_block, &[], next_test, &[]);

                b.switch_to_block(arm_block);
                b.seal_block(arm_block);
                env.push();
                if let Some(variant) = &variant {
                    let payload_tys = substitute_unknown(&variant.payload, &enum_args);
                    for (index, (bind, ty)) in binds.iter().zip(payload_tys.iter()).enumerate() {
                        let value = self.load_cval(b, ty, ptr, (16 + index * 8) as i32);
                        if is_owning(ty) {
                            self.emit_incref(b, cval_value(&value));
                        }
                        let var = b.declare_var(self.clif_ty_of(ty));
                        b.def_var(var, cval_value(&value));
                        env.insert(
                            bind.name.clone(),
                            Sym {
                                ty: ty.clone(),
                                var,
                            },
                        );
                    }
                }
                let result = self.lower_expr_for_binding(b, &arm.body, env)?;
                let ty = cval_ty(&result);
                if let Some(previous) = &result_ty {
                    if !has_unknown_payload && !matches!(previous, Ty::Unknown | Ty::Err) && !matches!(ty, Ty::Unknown | Ty::Err) && previous != &ty {
                        return Err(format!(
                            "'মিলাও'-এর শাখাগুলোর ফলের টাইপ এক নয়: '{}' এবং '{}'",
                            previous, ty
                        ));
                    }
                } else {
                    result_ty = Some(ty.clone());
                }
                if ty != Ty::Null {
                    let result_addr = b.ins().stack_addr(self.ptr_ty, result_slot, 0);
                    self.store_cval(b, &result, result_addr, 0);
                }
                let scope = env.pop_scope();
                self.decref_scope(b, &scope)?;
                self.emit_decref(b, &Ty::Enum(enum_name.clone(), vec![]), ptr)?;
                b.ins().jump(merge, &[]);

                b.switch_to_block(next_test);
                b.seal_block(next_test);
                continue;
            }

            b.switch_to_block(arm_block);
            b.seal_block(arm_block);
            env.push();
            let result = self.lower_expr_for_binding(b, &arm.body, env)?;
            let ty = cval_ty(&result);
            if let Some(previous) = &result_ty {
                if previous != &ty {
                    return Err(format!(
                        "'মিলাও'-এর শাখাগুলোর ফলের টাইপ এক নয়: '{}' এবং '{}'",
                        previous, ty
                    ));
                }
            } else {
                result_ty = Some(ty.clone());
            }
            if ty != Ty::Null {
                let result_addr = b.ins().stack_addr(self.ptr_ty, result_slot, 0);
                self.store_cval(b, &result, result_addr, 0);
            }
            let scope = env.pop_scope();
            self.decref_scope(b, &scope)?;
            self.emit_decref(b, &Ty::Enum(enum_name.clone(), vec![]), ptr)?;
            b.ins().jump(merge, &[]);
            break;
        }

        if !has_wildcard {
            self.emit_decref(b, &Ty::Enum(enum_name.clone(), vec![]), ptr)?;
            self.call_rt_void(b, "kl_match_fail", &[]);
            let invalid = b.ins().iconst(types::I64, 0);
            let result_addr = b.ins().stack_addr(self.ptr_ty, result_slot, 0);
            b.ins()
                .store(MemFlagsData::trusted(), invalid, result_addr, 0);
            b.ins().jump(merge, &[]);
        }

        b.switch_to_block(merge);
        b.seal_block(merge);
        let ty = result_ty.ok_or("'মিলাও'-এর কোনো ফল নির্ধারণ করা যায়নি")?;
        if ty == Ty::Null {
            Ok(CVal::Void)
        } else {
            let result_addr = b.ins().stack_addr(self.ptr_ty, result_slot, 0);
            let value = b.ins().load(
                self.clif_ty_of(&ty),
                MemFlagsData::trusted(),
                result_addr,
                0,
            );
            Ok(self.wrap_cval(&ty, value))
        }
    }

    fn lower_match_stmt(
        &mut self,
        b: &mut FunctionBuilder,
        m: &MatchStmt,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        let scrutinee = self.lower_expr_for_binding(b, &m.scrutinee, env)?;
        if let CVal::Txt(sptr) = scrutinee {
            return self.lower_match_stmt_txt(b, sptr, m, env, loops);
        }
        if let CVal::Tuple(tptr, tys) = scrutinee {
            return self.lower_match_stmt_tuple(b, tptr, &tys, m, env, loops);
        }
        let (ptr, enum_name, enum_args) = match scrutinee {
            CVal::Enum(ptr, name, args) => (ptr, name, args),
            other => {
                return Err(format!(
                    "'মিলাও'-এর স্ক্রুটিনি একটি enum মান হতে হবে (got {:?} at {}:{})",
                    cval_ty(&other),
                    m.scrutinee.pos.line,
                    m.scrutinee.pos.col
                ))
            }
        };
        let layout = self
            .enums
            .get(&enum_name)
            .cloned()
            .ok_or_else(|| format!("অজানা enum '{}'", enum_name))?;
        if m.arms.is_empty() {
            return Err("'মিলাও'-এ অন্তত একটি শাখা থাকতে হবে".into());
        }

        let tag = b.ins().load(types::I64, MemFlagsData::trusted(), ptr, 8);
        let merge = b.create_block();
        let mut has_wildcard = false;
        let mut reaches_merge = false;

        for arm in &m.arms {
            let (variant, binds, wildcard) = match &arm.pattern {
                Pattern::Variant { name, binds, .. } => {
                    let variant = layout
                        .variants
                        .iter()
                        .find(|item| item.name == name.name)
                        .cloned()
                        .ok_or_else(|| {
                            format!("'{}' enum-এ '{}' ভ্যারিয়েন্ট নেই", enum_name, name.name)
                        })?;
                    (Some(variant), binds.as_slice(), false)
                }
                Pattern::Qualified { variant, binds, .. } => {
                    let found = layout
                        .variants
                        .iter()
                        .find(|item| item.name == variant.name)
                        .cloned()
                        .ok_or_else(|| {
                            format!("'{}' enum-এ '{}' ভ্যারিয়েন্ট নেই", enum_name, variant.name)
                        })?;
                    (Some(found), binds.as_slice(), false)
                }
                Pattern::Wildcard(_) => {
                    has_wildcard = true;
                    (None, &[] as &[Ident], true)
                }
                Pattern::Tuple(_, _) | Pattern::Literal(_, _) => {
                    return Err("'মিলাও'-এর এই প্যাটার্ন নেটিভ enum ম্যাচে সমর্থিত নয়".into());
                }
            };
            if let Some(variant) = &variant {
                if binds.len() != variant.payload.len() {
                    return Err(format!(
                        "'{}' প্যাটার্নে {}টি বাইন্ডিং দরকার",
                        variant.name,
                        variant.payload.len()
                    ));
                }
            }

            let arm_block = b.create_block();
            if wildcard {
                b.ins().jump(arm_block, &[]);
            } else {
                let next_test = b.create_block();
                let expected = b.ins().iconst(types::I64, variant.as_ref().unwrap().tag);
                let matches = b.ins().icmp(IntCC::Equal, tag, expected);
                b.ins().brif(matches, arm_block, &[], next_test, &[]);
                b.switch_to_block(arm_block);
                b.seal_block(arm_block);
                env.push();
                let payload_tys = substitute_unknown(
                    &variant.as_ref().unwrap().payload,
                    &enum_args,
                );
                for (index, (bind, ty)) in
                    binds.iter().zip(payload_tys.iter()).enumerate()
                {
                    let value = self.load_cval(b, ty, ptr, (16 + index * 8) as i32);
                    if is_owning(ty) {
                        self.emit_incref(b, cval_value(&value));
                    }
                    let var = b.declare_var(self.clif_ty_of(ty));
                    b.def_var(var, cval_value(&value));
                    env.insert(
                        bind.name.clone(),
                        Sym {
                            ty: ty.clone(),
                            var,
                        },
                    );
                }
                self.emit_decref(b, &Ty::Enum(enum_name.clone(), vec![]), ptr)?;
                let terminated = self.lower_stmts(b, &arm.body.stmts, env, loops)?;
                let arm_scope = env.pop_scope();
                if !terminated {
                    self.decref_scope(b, &arm_scope)?;
                    b.ins().jump(merge, &[]);
                    reaches_merge = true;
                }
                b.switch_to_block(next_test);
                b.seal_block(next_test);
                continue;
            }

            b.switch_to_block(arm_block);
            b.seal_block(arm_block);
            env.push();
            self.emit_decref(b, &Ty::Enum(enum_name.clone(), vec![]), ptr)?;
            let terminated = self.lower_stmts(b, &arm.body.stmts, env, loops)?;
            let arm_scope = env.pop_scope();
            if !terminated {
                self.decref_scope(b, &arm_scope)?;
                b.ins().jump(merge, &[]);
                reaches_merge = true;
            }
            break;
        }

        if !has_wildcard {
            self.emit_decref(b, &Ty::Enum(enum_name, vec![]), ptr)?;
            self.call_rt_void(b, "kl_match_fail", &[]);
            b.ins().jump(merge, &[]);
            reaches_merge = true;
        }
        b.switch_to_block(merge);
        b.seal_block(merge);
        if reaches_merge {
            Ok(false)
        } else {
            b.ins()
                .trap(cranelift_codegen::ir::TrapCode::unwrap_user(1));
            Ok(true)
        }
    }

    /// String-literal match statement: `মিলাও <string> { "pat" => ..., _ => ... }`.
    /// Compares the scrutinee string against each literal pattern in turn using
    /// the same `kl_str_cplen`/`kl_str_starts_with` equality the binary `==`
    /// lowering uses, branching to the first matching arm.
    fn lower_match_stmt_txt(
        &mut self,
        b: &mut FunctionBuilder,
        sptr: Value,
        m: &MatchStmt,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        if m.arms.is_empty() {
            return Err("'মিলাও'-এ অন্তত একটি শাখা থাকতে হবে".into());
        }
        let merge = b.create_block();
        let mut has_wildcard = false;
        let mut reaches_merge = false;

        for arm in &m.arms {
            let arm_block = b.create_block();
            match &arm.pattern {
                Pattern::Wildcard(_) => {
                    has_wildcard = true;
                    b.ins().jump(arm_block, &[]);
                }
                Pattern::Literal(Lit::Str(s), _) => {
                    let lit = self.lit_str(b, s)?;
                    let len_s = self.call_rt(b, "kl_str_cplen", &[sptr]);
                    let len_l = self.call_rt(b, "kl_str_cplen", &[lit]);
                    let same_len = b.ins().icmp(IntCC::Equal, len_s, len_l);
                    let starts = self.call_rt(b, "kl_str_starts_with", &[sptr, lit]);
                    let eq = b.ins().band(same_len, starts);
                    let next_test = b.create_block();
                    b.ins().brif(eq, arm_block, &[], next_test, &[]);
                    b.switch_to_block(arm_block);
                    b.seal_block(arm_block);
                    env.push();
                    let terminated = self.lower_stmts(b, &arm.body.stmts, env, loops)?;
                    let arm_scope = env.pop_scope();
                    if !terminated {
                        self.decref_scope(b, &arm_scope)?;
                        b.ins().jump(merge, &[]);
                        reaches_merge = true;
                    }
                    b.switch_to_block(next_test);
                    b.seal_block(next_test);
                    continue;
                }
                _ => {
                    return Err(
                        "'মিলাও'-এর এই প্যাটার্ন স্ট্রিং ম্যাচে সমর্থিত নয়".into()
                    );
                }
            }
            b.switch_to_block(arm_block);
            b.seal_block(arm_block);
            env.push();
            let terminated = self.lower_stmts(b, &arm.body.stmts, env, loops)?;
            let arm_scope = env.pop_scope();
            if !terminated {
                self.decref_scope(b, &arm_scope)?;
                b.ins().jump(merge, &[]);
                reaches_merge = true;
            }
            break;
        }

        if !has_wildcard {
            self.call_rt_void(b, "kl_match_fail", &[]);
            b.ins().jump(merge, &[]);
            reaches_merge = true;
        }
        b.switch_to_block(merge);
        b.seal_block(merge);
        if reaches_merge {
            Ok(false)
        } else {
            b.ins()
                .trap(cranelift_codegen::ir::TrapCode::unwrap_user(1));
            Ok(true)
        }
    }

    /// Tuple-of-enums match statement: `মিলাও (a, b) { (Variant(x), Variant(y)) => ... }`.
    /// Each tuple element is an enum value; a sub-pattern that is a variant
    /// contributes a tag test, and all element tests must pass for the arm to
    /// run. Variant payloads are bound with the scrutinee's concrete type args.
    fn lower_match_stmt_tuple(
        &mut self,
        b: &mut FunctionBuilder,
        tptr: Value,
        tys: &[Ty],
        m: &MatchStmt,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        if m.arms.is_empty() {
            return Err("'মিলাও'-এ অন্তত একটি শাখা থাকতে হবে".into());
        }
        let merge = b.create_block();
        let mut has_wildcard = false;
        let mut reaches_merge = false;

        for arm in &m.arms {
            let subs = match &arm.pattern {
                Pattern::Wildcard(_) => {
                    has_wildcard = true;
                    let arm_block = b.create_block();
                    b.ins().jump(arm_block, &[]);
                    b.switch_to_block(arm_block);
                    b.seal_block(arm_block);
                    env.push();
                    let terminated = self.lower_stmts(b, &arm.body.stmts, env, loops)?;
                    let arm_scope = env.pop_scope();
                    if !terminated {
                        self.decref_scope(b, &arm_scope)?;
                        b.ins().jump(merge, &[]);
                        reaches_merge = true;
                    }
                    break;
                }
                Pattern::Tuple(subs, _) => subs,
                _ => {
                    return Err(
                        "'মিলাও'-এর এই প্যাটার্ন টিউপল ম্যাচে সমর্থিত নয়".into()
                    );
                }
            };
            if subs.len() != tys.len() {
                return Err(format!(
                    "টিউপল প্যাটার্নে {}টি উপাদান দরকার, স্ক্রুটিনিতে {}টি",
                    subs.len(),
                    tys.len()
                ));
            }

            // Compute the AND of each element's tag test.
            let arm_block = b.create_block();
            let next_test = b.create_block();
            let mut cond: Option<Value> = None;
            for (i, sub) in subs.iter().enumerate() {
                let (variant, _binds) = match sub {
                    Pattern::Variant { name, binds, .. } => {
                        let (enum_name, layout) = self
                            .enum_layout_for_ty(&tys[i])
                            .ok_or_else(|| "টিউপল উপাদান একটি enum হতে হবে".to_string())?;
                        let v = layout
                            .variants
                            .iter()
                            .find(|v| v.name == name.name)
                            .cloned()
                            .ok_or_else(|| {
                                format!("'{}' enum-এ '{}' ভ্যারিয়েন্ট নেই", enum_name, name.name)
                            })?;
                        (v, binds.as_slice())
                    }
                    Pattern::Qualified { variant, binds, .. } => {
                        let (enum_name, layout) = self
                            .enum_layout_for_ty(&tys[i])
                            .ok_or_else(|| "টিউপল উপাদান একটি enum হতে হবে".to_string())?;
                        let v = layout
                            .variants
                            .iter()
                            .find(|v| v.name == variant.name)
                            .cloned()
                            .ok_or_else(|| {
                                format!("'{}' enum-এ '{}' ভ্যারিয়েন্ট নেই", enum_name, variant.name)
                            })?;
                        (v, binds.as_slice())
                    }
                    Pattern::Wildcard(_) => continue,
                    _ => return Err("টিউপল উপাদান প্যাটার্ন সমর্থিত নয়".into()),
                };
                let elem_ptr = b.ins().load(
                    self.ptr_ty,
                    MemFlagsData::trusted(),
                    tptr,
                    (i * 8) as i32,
                );
                let tag = b
                    .ins()
                    .load(self.ptr_ty, MemFlagsData::trusted(), elem_ptr, 8);
                let expected = b.ins().iconst(self.ptr_ty, variant.tag);
                let eq = b.ins().icmp(IntCC::Equal, tag, expected);
                cond = Some(match cond {
                    Some(prev) => b.ins().band(prev, eq),
                    None => eq,
                });
            }
            let cond = cond.unwrap_or_else(|| b.ins().iconst(types::I64, 1));
            b.ins().brif(cond, arm_block, &[], next_test, &[]);
            b.switch_to_block(arm_block);
            b.seal_block(arm_block);
            env.push();
            // Bind payloads for each variant sub-pattern.
            for (i, sub) in subs.iter().enumerate() {
                let (binds, payload) = match sub {
                    Pattern::Variant { name, binds, .. } => {
                        let (_, layout) = self.enum_layout_for_ty(&tys[i]).unwrap();
                        let v = layout
                            .variants
                            .iter()
                            .find(|v| v.name == name.name)
                            .cloned()
                            .unwrap();
                        (binds.as_slice(), v.payload.clone())
                    }
                    Pattern::Qualified { variant, binds, .. } => {
                        let (_, layout) = self.enum_layout_for_ty(&tys[i]).unwrap();
                        let v = layout
                            .variants
                            .iter()
                            .find(|v| v.name == variant.name)
                            .cloned()
                            .unwrap();
                        (binds.as_slice(), v.payload.clone())
                    }
                    _ => continue,
                };
                let enum_args = match &tys[i] {
                    Ty::Enum(_, args) => args.clone(),
                    _ => Vec::new(),
                };
                let payload_tys = substitute_unknown(&payload, &enum_args);
                let elem_ptr = b.ins().load(
                    self.ptr_ty,
                    MemFlagsData::trusted(),
                    tptr,
                    (i * 8) as i32,
                );
                for (j, (bind, ty)) in binds.iter().zip(payload_tys.iter()).enumerate() {
                    let value = self.load_cval(b, ty, elem_ptr, (16 + j * 8) as i32);
                    if is_owning(ty) {
                        self.emit_incref(b, cval_value(&value));
                    }
                    let var = b.declare_var(self.clif_ty_of(ty));
                    b.def_var(var, cval_value(&value));
                    env.insert(
                        bind.name.clone(),
                        Sym {
                            ty: ty.clone(),
                            var,
                        },
                    );
                }
            }
            let terminated = self.lower_stmts(b, &arm.body.stmts, env, loops)?;
            let arm_scope = env.pop_scope();
            if !terminated {
                self.decref_scope(b, &arm_scope)?;
                b.ins().jump(merge, &[]);
                reaches_merge = true;
            }
            b.switch_to_block(next_test);
            b.seal_block(next_test);
        }

        if !has_wildcard {
            self.call_rt_void(b, "kl_match_fail", &[]);
            b.ins().jump(merge, &[]);
            reaches_merge = true;
        }
        b.switch_to_block(merge);
        b.seal_block(merge);
        if reaches_merge {
            Ok(false)
        } else {
            b.ins()
                .trap(cranelift_codegen::ir::TrapCode::unwrap_user(1));
            Ok(true)
        }
    }

    fn enum_layout_for_ty(&self, ty: &Ty) -> Option<(String, EnumLayout)> {
        match ty {
            Ty::Enum(name, _) => self
                .enums
                .get(name)
                .cloned()
                .map(|layout| (name.clone(), layout)),
            _ => None,
        }
    }

    fn capture_closure_env(
        &mut self,
        b: &mut FunctionBuilder,
        free_vars: &[String],
        env: &Env,
    ) -> Result<Value, String> {
        let count = b.ins().iconst(types::I64, free_vars.len() as i64);
        let closure_env = self.call_rt(b, "kl_closure_env_new", &[count]);
        if free_vars.is_empty() {
            return Ok(closure_env);
        }

        for (index, name) in free_vars.iter().enumerate() {
            let Some(sym) = env.lookup(name) else {
                continue;
            };
            let value = b.use_var(sym.var);
            let index = b.ins().iconst(types::I64, index as i64);
            match &sym.ty {
                Ty::Dec => {
                    self.call_rt_void(b, "kl_closure_env_set_f64", &[closure_env, index, value]);
                }
                Ty::Num | Ty::Bool | Ty::Ch => {
                    self.call_rt_void(b, "kl_closure_env_set_i64", &[closure_env, index, value]);
                }
                Ty::Txt
                | Ty::Arr(_)
                | Ty::Tuple(_)
                | Ty::Shared(_)
                | Ty::Struct(_, _)
                | Ty::Enum(_, _)
                | Ty::Map(_, _)
                | Ty::Func(_, _) => {
                    if is_owning(&sym.ty) {
                        self.emit_incref(b, value);
                    }
                    let drop_addr = self.drop_addr_for(b, &sym.ty)?;
                    self.call_rt_void(
                        b,
                        "kl_closure_env_set_ptr",
                        &[closure_env, index, value, drop_addr],
                    );
                }
                Ty::Unknown => {
                    let drop_addr = b.ins().iconst(self.ptr_ty, 0);
                    self.call_rt_void(
                        b,
                        "kl_closure_env_set_ptr",
                        &[closure_env, index, value, drop_addr],
                    );
                }
                Ty::Null | Ty::Err => {}
            }
        }
        Ok(closure_env)
    }

    fn lower_expr(
        &mut self,
        b: &mut FunctionBuilder,
        e: &Expr,
        env: &mut Env,
    ) -> Result<CVal, String> {
        match &e.kind {
            ExprKind::Lit(l) => self.lower_lit(b, l, env),
            ExprKind::Ident(id) => {
                if let Some(sym) = env.lookup(&id.name) {
                    let v = b.use_var(sym.var);
                    let ty = &sym.ty;
                    if let Ty::Func(_, _) = ty {
                        return Ok(CVal::Func(v, Box::new(ty.clone()), None, Vec::new()));
                    }
                    return Ok(self.wrap_cval(ty, v));
                }
                // Not a local — may be a top-level `ধ্রুবক`, whose
                // initializer is re-lowered here (see `Gen::consts`).
                if let Some((data_id, inner_ty, _)) = self.shared_consts.get(&id.name).cloned() {
                    let gv = self.module.declare_data_in_func(data_id, b.func);
                    let addr = b.ins().symbol_value(self.ptr_ty, gv);
                    return Ok(self.load_cval(b, &Ty::Shared(Box::new(inner_ty)), addr, 0));
                }
                if let Some(init) = self.consts.get(&id.name).cloned() {
                    return self.lower_expr(b, &init, env);
                }
                if let Some(info) = self.funcs.get(&id.name).cloned() {
                    let fref = self.module.declare_func_in_func(info.id, b.func);
                    let ptr = b.ins().func_addr(self.ptr_ty, fref);
                    let ty = Ty::Func(info.params.clone(), Box::new(info.ret.clone()));
                    let closure_env = if info.is_extern {
                        None
                    } else if info.free_vars.is_empty() {
                        Some(b.ins().iconst(self.ptr_ty, 0))
                    } else {
                        Some(self.capture_closure_env(b, &info.free_vars, env)?)
                    };
                    let env_ptr = closure_env.unwrap_or_else(|| b.ins().iconst(self.ptr_ty, 0));
                    let closure_ptr = self.call_rt(b, "kl_closure_new", &[ptr, env_ptr]);
                    return Ok(CVal::Func(
                        closure_ptr,
                        Box::new(ty),
                        closure_env,
                        info.free_vars.clone(),
                    ));
                }
                Err(format!("অজানা ভ্যারিয়েবল '{}'", id.name))
            }
            ExprKind::Unary(op, inner) => self.lower_unary(b, *op, inner, env),
            ExprKind::Binary(op, l, r) => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    let lv = self.lower_expr_for_binding(b, l, env)?;
                    let CVal::Bool(left) = lv else {
                        return Err("লজিক্যাল অপারেটরের বাম অপারেন্ড 'বুলিয়ান' হতে হবে".into());
                    };
                    let rhs_blk = b.create_block();
                    let short_blk = b.create_block();
                    let merge = b.create_block();
                    b.append_block_param(merge, types::I8);
                    match op {
                        BinOp::And => b.ins().brif(left, rhs_blk, &[], short_blk, &[]),
                        BinOp::Or => b.ins().brif(left, short_blk, &[], rhs_blk, &[]),
                        _ => unreachable!(),
                    };
                    b.switch_to_block(rhs_blk);
                    b.seal_block(rhs_blk);
                    let rv = self.lower_expr_for_binding(b, r, env)?;
                    let CVal::Bool(right) = rv else {
                        let dummy = b.ins().iconst(types::I8, 0);
                        b.ins().jump(merge, &[BlockArg::Value(dummy)]);
                        b.switch_to_block(short_blk);
                        b.seal_block(short_blk);
                        let short_value = b.ins().iconst(
                            types::I8,
                            if *op == BinOp::And { 0 } else { 1 },
                        );
                        b.ins().jump(merge, &[BlockArg::Value(short_value)]);
                        b.switch_to_block(merge);
                        b.seal_block(merge);
                        return Err("লজিক্যাল অপারেটরের ডান অপারেন্ড 'বুলিয়ান' হতে হবে".into());
                    };
                    b.ins().jump(merge, &[BlockArg::Value(right)]);
                    b.switch_to_block(short_blk);
                    b.seal_block(short_blk);
                    let short_value = b.ins().iconst(
                        types::I8,
                        if *op == BinOp::And { 0 } else { 1 },
                    );
                    b.ins().jump(merge, &[BlockArg::Value(short_value)]);
                    b.switch_to_block(merge);
                    b.seal_block(merge);
                    let result = b.block_params(merge)[0];
                    Ok(CVal::Bool(result))
                } else {
                    self.lower_binary(b, *op, l, r, env)
                }
            }
            ExprKind::Assign(lv, rhs) => self.lower_assign(b, lv, rhs, env),
            ExprKind::Postfix(base, suffixes) => {
                // A suffix-less Postfix (`base` wrapped with no `[...]`/
                // `.field`/`(...)` at all) is just `base` — compound-assign
                // desugaring (`x += rhs` -> `x = <postfix x> + rhs`) builds
                // exactly this for a plain scalar target, since it reuses
                // the same idx/field suffix list the indexed/field cases
                // use, which is empty here. Mirrors the interpreter, which
                // falls back to a plain variable lookup in the same case.
                if suffixes.is_empty() {
                    return self.lower_expr(b, base, env);
                }
                if let ExprKind::Ident(id) = &base.kind {
                    if let [Suffix::Call(_, args, _)] = suffixes.as_slice() {
                        match id.name.as_str() {
                            "ম্যাপ_তৈরি" => {
                                let v = self.lower_map_new(
                                    b,
                                    &Ty::Txt,
                                    &Ty::Unknown,
                                )?;
                                return Ok(v);
                            }
                            "লেখো" => return self.lower_print(b, args, env),
                            "দৈর্ঘ্য" => return self.lower_length(b, args, env),
                            "কপি" => return self.lower_copy(b, args, env),
                            "সাজাও" => return self.lower_sort(b, args, env),
                            "যোগ_করো" => return self.lower_push(b, args, env),
                            "লেখায়" => return self.lower_to_text(b, args, env),
                            "কোডে" => {
                                if args.len() != 1 {
                                    return Err("'কোডে' ঠিক একটি আর্গুমেন্ট নেয়".into());
                                }
                                return match self.lower_expr(b, &args[0], env)? {
                                    CVal::Ch(ch) => Ok(CVal::Num(ch)),
                                    _ => Err("'কোডে' 'অক্ষর' নেয়".into()),
                                };
                            }
                            "অক্ষরে" => {
                                if args.len() != 1 {
                                    return Err("'অক্ষরে' ঠিক একটি আর্গুমেন্ট নেয়".into());
                                }
                                let n = self.lower_expr_num(b, &args[0], env)?;
                                return Ok(CVal::Ch(self.call_rt(b, "kl_char_from_num", &[n])));
                            }
                            "সংখ্যায়" => {
                                return self.lower_parse(b, args, env, false)
                            }
                            "দশমিকে" => return self.lower_parse(b, args, env, true),
                            "শেয়ার_করো" => {
                                return self.lower_share(b, args, env)
                            }
                            "মান" => return self.lower_shared_get(b, args, env),
                            "বসাও" => return self.lower_shared_set(b, args, env),
                            // Reads a line from stdin — a builtin, not a
                            // `ফাইল` member, since it reads from the user.
                            "পড়ো_লাইন" => {
                                if !args.is_empty() {
                                    return Err("M3 codegen: পড়ো_লাইন() কোনো আর্গুমেন্ট নেয় না".into());
                                }
                                return Ok(CVal::Txt(self.call_rt(b, "kl_io_read_line", &[])));
                            }
                            "আছে_কি" => return self.lower_map_contains(b, args, env),
                            "চাবি_গুলো" => {
                                return self.lower_map_keys(b, args, env)
                            }
                            "চাবি_মুছো" => {
                                return self.lower_map_delete_key(b, args, env)
                            }
                            _ => {}
                        }
                        if self.structs.contains_key(&id.name) {
                            return self.lower_struct_new(b, &id.name, args, env);
                        }
                        if let Some((enum_name, variant)) = self.find_enum_variant(&id.name) {
                            return self.lower_enum_new(b, &enum_name, &variant, args, env);
                        }
                        if self.funcs.contains_key(&id.name) {
                            return self.lower_call(b, &id.name, args, env);
                        }
                    }
                }
                if let ExprKind::Qualified { module, name } = &base.kind {
                    if let [Suffix::Call(_, args, _)] = suffixes.as_slice() {
                        if let Some((enum_name, variant)) = self.find_enum_variant(&name.name) {
                            return self.lower_enum_new(b, &enum_name, &variant, args, env);
                        }
                        if self.structs.contains_key(&name.name) {
                            return self.lower_struct_new(b, &name.name, args, env);
                        }
                        // struct_var.field(...) isn't a thing in Kolom (no
                        // first-class functions), so Qualified+Call is
                        // unambiguously a stdlib module call.
                        return self.lower_stdlib_call(b, &module.name, &name.name, args, env);
                    }
                }
                let call_prefix_len = match &base.kind {
                    ExprKind::Ident(_) if matches!(suffixes.first(), Some(Suffix::Call(..))) => {
                        Some(1)
                    }
                    ExprKind::Ident(_)
                        if suffixes.len() >= 2
                            && matches!(suffixes.first(), Some(Suffix::Field(_)))
                            && matches!(suffixes.get(1), Some(Suffix::Call(..))) =>
                    {
                        Some(2)
                    }
                    ExprKind::Qualified { .. }
                        if matches!(suffixes.first(), Some(Suffix::Call(..))) =>
                    {
                        Some(1)
                    }
                    _ => None,
                };
                if let Some(prefix_len) = call_prefix_len {
                    let rest = &suffixes[prefix_len..];
                    if !rest.is_empty() && rest.iter().all(is_access_suffix) {
                        let call = Expr {
                            kind: ExprKind::Postfix(
                                Box::new((**base).clone()),
                                suffixes[..prefix_len].to_vec(),
                            ),
                            pos: e.pos,
                        };
                        let mut cur = self.lower_expr(b, &call, env)?;
                        for suffix in rest {
                            cur = match suffix {
                                Suffix::Index(ix, _) => self.apply_index(b, cur, ix, env)?,
                                Suffix::Field(fld) => self.apply_field(b, cur, fld)?,
                                Suffix::TupleIndex(idx, _) => {
                                    self.apply_tuple_index(b, cur, *idx, env)?
                                }
                                Suffix::Call(..) => {
                                    unreachable!("filtered out by is_access_suffix")
                                }
                            };
                        }
                        return Ok(cur);
                    }
                }
                // A run of one or more `[...]`/`.field` suffixes with no
                // call among them — `arr[i]`, `s.field`, and their chains
                // (`ম্যাট্রিক্স[i][j]`, `s.field[i]`, ...). Folds the base
                // through each suffix in turn via `apply_index`/`apply_field`
                // rather than re-lowering an intermediate `Expr` per step.
                if !suffixes.is_empty() && suffixes.iter().all(is_access_suffix) {
                    let mut cur = self.lower_expr(b, base, env)?;
                    for sfx in suffixes {
                        cur = match sfx {
                            Suffix::Index(ix, _) => self.apply_index(b, cur, ix, env)?,
                            Suffix::Field(fld) => self.apply_field(b, cur, fld)?,
                            Suffix::TupleIndex(idx, _) => {
                                self.apply_tuple_index(b, cur, *idx, env)?
                            }
                            Suffix::Call(..) => {
                                unreachable!("filtered out by the all() check above")
                            }
                        };
                    }
                    return Ok(cur);
                }
                // module.func() — `system.argv()`, `file.read(path)`, etc.
                // Parsed as Postfix(Ident(module), [Field(func), Call(args)]).
                // Routes through lower_stdlib_call which handles both package
                // functions (mangled `module::func` keys in self.funcs) and
                // stdlib functions (match table on (module, item)).
                if let ExprKind::Ident(id) = &base.kind {
                    if suffixes.len() == 2 {
                        if let [Suffix::Field(func_name), Suffix::Call(_, args, _)] =
                            suffixes.as_slice()
                        {
                            return self.lower_stdlib_call(b, &id.name, &func_name.name, args, env);
                        }
                    }
                }
                // First-class function call: expr(args)
                // If the base expression evaluates to a function value, call it
                if let [Suffix::Call(_, args, _)] = suffixes.as_slice() {
                    let func_val = self.lower_expr(b, base, env)?;
                    if let CVal::Func(_, _, _, _) = func_val {
                        return self.lower_call_first_class(b, func_val, args, env);
                    }
                }
                // Method call on an access chain: `obj.field[i].method(args)`.
                // Split into access-prefix + [Field(method), Call(args)], lower
                // the prefix to a CVal, then dispatch as a builtin method call
                // (method name maps to the same builtin as the free-function form).
                if suffixes.len() >= 2 {
                    let (prefix, tail) = suffixes.split_at(suffixes.len() - 2);
                    if let [Suffix::Field(method), Suffix::Call(_, args, _)] = tail {
                        if prefix.iter().all(is_access_suffix) {
                            let mut cur = self.lower_expr(b, base, env)?;
                            for sfx in prefix {
                                cur = match sfx {
                                    Suffix::Index(ix, _) => self.apply_index(b, cur, ix, env)?,
                                    Suffix::Field(fld) => self.apply_field(b, cur, fld)?,
                                    Suffix::TupleIndex(idx, _) => {
                                        self.apply_tuple_index(b, cur, *idx, env)?
                                    }
                                    Suffix::Call(..) => unreachable!(),
                                };
                            }
                            return match method.name.as_str() {
                                "আছে_কি" => {
                                    if args.len() != 1 {
                                        return Err("M3 codegen: আছে_কি() ১টি আর্গুমেন্ট নেয়".into());
                                    }
                                    let (map_ptr, _, _) = match cur {
                                        CVal::Map(p, k, v) => (p, k, v),
                                        _ => return Err("M3 codegen: আছে_কি() ম্যাপ প্রত্যাশিত".into()),
                                    };
                                    let kv = self.lower_expr(b, &args[0], env)?;
                                    let key_bits = self.map_key_bits(b, &kv)?;
                                    let slot = self.call_rt(b, "kl_map_find", &[map_ptr, key_bits]);
                                    let zero = b.ins().iconst(self.ptr_ty, 0);
                                    let found = b.ins().icmp(IntCC::NotEqual, slot, zero);
                                    return Ok(CVal::Bool(found));
                                }
                                _ => Err(format!(
                                    "M3 codegen: unsupported method '{}'",
                                    method.name
                                )),
                            };
                        }
                    }
                }
                Err(format!(
                    "M3 codegen: unsupported postfix expression: base={:?}, suffixes={:?}",
                    base.kind, suffixes
                ))
            }
            ExprKind::Qualified { module, name } => {
                // The parser can't distinguish `struct_var.field` from
                // `stdlib_module.item` syntactically — both are `Ident.Ident`.
                // If `module` resolves to a local Struct-typed variable,
                // treat this as a field read; otherwise it's an actual
                // stdlib access. Bare stdlib constants (`গণিত`-এর `পাই`/`ই`,
                // `গ্রাফিক্স`-এর কী-কোড ধ্রুবকগুলো) are checked directly
                // here rather than generalizing the whole `StdSig::Const`
                // mechanism — sema already carries their *type*, but not
                // their runtime value, and there are few enough of these
                // that a second per-backend copy of the values (interp has
                // its own, in `Interp::eval`'s `ExprKind::Qualified` arm) is
                // simpler than inventing a shared value table for it.
                if env.lookup(&module.name).is_none() {
                    match (module.name.as_str(), name.name.as_str()) {
                        ("গণিত", "পাই") => {
                            let v = b.ins().f64const(std::f64::consts::PI);
                            return Ok(CVal::Dec(v));
                        }
                        ("গণিত", "ই") => {
                            let v = b.ins().f64const(std::f64::consts::E);
                            return Ok(CVal::Dec(v));
                        }
                        // Win32 ভার্চুয়াল-কী কোড — `kolom_runtime::ui`-এর
                        // `wndproc`-এর সাথে মিলিয়ে রাখা।
                        ("গ্রাফিক্স", "উপরের_তীর") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x26)))
                        }
                        ("গ্রাফিক্স", "নিচের_তীর") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x28)))
                        }
                        ("গ্রাফিক্স", "বামের_তীর") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x25)))
                        }
                        ("গ্রাফিক্স", "ডানের_তীর") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x27)))
                        }
                        ("গ্রাফিক্স", "স্পেস") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x20)))
                        }
                        ("গ্রাফিক্স", "এন্টার") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x0D)))
                        }
                        ("গ্রাফিক্স", "এস্কেপ") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x1B)))
                        }
                        ("গ্রাফিক্স", "শিফট") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x10)))
                        }
                        ("গ্রাফিক্স", "কন্ট্রোল") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x11)))
                        }
                        ("গ্রাফিক্স", "ট্যাব") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x09)))
                        }
                        ("গ্রাফিক্স", "ব্যাকস্পেস") => {
                            return Ok(CVal::Num(b.ins().iconst(types::I64, 0x08)))
                        }
                        _ => {}
                    }
                }
                if let Some(sym) = env.lookup(&module.name) {
                    let struct_name = match &sym.ty {
                        Ty::Struct(sname, _) => Some(sname.clone()),
                        Ty::Shared(inner) => match inner.as_ref() {
                            Ty::Struct(sname, _) => Some(sname.clone()),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(sname) = struct_name {
                        let layout = self
                            .structs
                            .get(&sname)
                            .cloned()
                            .ok_or_else(|| format!("অজানা struct '{}'", sname))?;
                        let idx = layout
                            .fields
                            .iter()
                            .position(|(fname, _)| fname == &name.name)
                            .ok_or_else(|| format!("'{}'-এ '{}' ফিল্ড নেই", sname, name.name))?;
                        let fty = layout.fields[idx].1.clone();
                        let ptr = b.use_var(sym.var);
                        let offset = (8 + idx * 8) as i32;
                        return Ok(self.load_cval(b, &fty, ptr, offset));
                    }
                }
                if let Some((enum_name, variant)) = self.find_enum_variant(&name.name) {
                    return self.lower_enum_new(b, &enum_name, &variant, &[], env);
                }
                Err(format!(
                    "M2 codegen: module-qualified call (stdlib) not yet supported: {}.{}",
                    module.name, name.name
                ))
            }
            ExprKind::FieldAssign(base_id, fld, rhs) => {
                self.lower_field_assign(b, base_id, fld, rhs, env)
            }
            ExprKind::Match(m) => self.lower_match(b, m, env),
            ExprKind::Tuple(items) => self.lower_tuple_lit(b, items, env),
            ExprKind::Nested(block) => self.lower_nested_block(b, block, env),
        }
    }

    fn lower_nested_block(
        &mut self,
        b: &mut FunctionBuilder,
        block: &Block,
        env: &mut Env,
    ) -> Result<CVal, String> {
        env.push();
        let mut loops = Vec::new();
        let mut value = CVal::Void;
        let mut terminated = false;
        for (index, stmt) in block.stmts.iter().enumerate() {
            match stmt {
                Stmt::Expr(expr) if index + 1 == block.stmts.len() => {
                    value = self.lower_expr_for_binding(b, expr, env)?;
                }
                Stmt::Expr(expr) => {
                    let discarded = self.lower_expr_for_binding(b, expr, env)?;
                    let ty = cval_ty(&discarded);
                    if is_owning(&ty) {
                        self.emit_decref(b, &ty, cval_value(&discarded))?;
                    }
                }
                Stmt::Return(ret) => {
                    value = match &ret.value {
                        Some(expr) => self.lower_expr_for_binding(b, expr, env)?,
                        None => CVal::Void,
                    };
                    break;
                }
                _ => {
                    if self.lower_stmt(b, stmt, env, &mut loops)? {
                        terminated = true;
                        break;
                    }
                }
            }
        }
        let scope = env.pop_scope();
        if terminated {
            return Err("ব্লক এক্সপ্রেশনের ভেতরে বাইরের কন্ট্রোল-ফ্লো সমর্থিত নয়".into());
        }
        self.decref_scope(b, &scope)?;
        Ok(value)
    }

    fn lower_assign(
        &mut self,
        b: &mut FunctionBuilder,
        lv: &LValue,
        rhs: &Expr,
        env: &mut Env,
    ) -> Result<CVal, String> {
        match &lv.base.kind {
            ExprKind::Ident(id) => {
                let rv = self.lower_expr_for_binding(b, rhs, env)?;
                let sym = env
                    .lookup(&id.name)
                    .ok_or_else(|| format!("অজানা ভ্যারিয়েবল '{}'", id.name))?;
                if is_owning(&sym.ty) {
                    let old = b.use_var(sym.var);
                    self.emit_decref(b, &sym.ty, old)?;
                }
                b.def_var(sym.var, cval_value(&rv));
                Ok(rv)
            }
            ExprKind::Qualified { module, name } => {
                self.lower_field_assign(b, module, name, rhs, env)
            }
            ExprKind::Postfix(base, suffixes) => {
                self.lower_postfix_assign(b, base, suffixes, rhs, env)
            }
            _ => Err("M3 codegen: এই assignment target নেটিভ কম্পাইলে সমর্থিত নয়".into()),
        }
    }

    fn lower_field_assign(
        &mut self,
        b: &mut FunctionBuilder,
        base_id: &Ident,
        fld: &Ident,
        rhs: &Expr,
        env: &mut Env,
    ) -> Result<CVal, String> {
        let sym = env
            .lookup(&base_id.name)
            .ok_or_else(|| format!("অজানা ভ্যারিয়েবল '{}'", base_id.name))?;
        let rv = self.lower_expr_for_binding(b, rhs, env)?;
        let ptr = b.use_var(sym.var);
        let (slot, fty) = match &sym.ty {
            Ty::Struct(name, _) => {
                let layout = self
                    .structs
                    .get(name)
                    .cloned()
                    .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                let idx = layout
                    .fields
                    .iter()
                    .position(|(fname, _)| fname == &fld.name)
                    .ok_or_else(|| format!("'{}'-এ '{}' ফিল্ড নেই", name, fld.name))?;
                let offset = b.ins().iconst(self.ptr_ty, (8 + idx * 8) as i64);
                let slot = b.ins().iadd(ptr, offset);
                (slot, layout.fields[idx].1.clone())
            }
            Ty::Map(key_ty, val_ty) if **key_ty == Ty::Txt => {
                let key = self.make_str(b, fld.name.as_bytes())?;
                let key_bits = self.map_key_bits(b, &key)?;
                let slot = self.lower_map_set_slot(b, ptr, key_bits, None, Some(sym.var))?;
                (slot, (**val_ty).clone())
            }
            _ => return Err("M2 codegen: '.' assign শুধু struct বা ম্যাপে প্রযোজ্য".into()),
        };
        if is_owning(&fty) {
            let old = self.load_cval(b, &fty, slot, 0);
            let oldv = cval_value(&old);
            self.emit_decref(b, &fty, oldv)?;
        }
        self.store_cval(b, &rv, slot, 0);
        Ok(rv)
    }

    /// Resolves an access chain (`a.b[0].c` …) to its value plus the address
    /// of the slot holding that value's pointer, when addressable — needed so
    /// a map/array stored through the chain can be written back after a
    /// growth `realloc` moves it (see `lower_map_set_slot`/`lower_push`).
    fn access_chain_slot(
        &mut self,
        b: &mut FunctionBuilder,
        target: &Expr,
        env: &mut Env,
    ) -> Result<(CVal, Option<Value>), String> {
        let (base, suffixes) = match &target.kind {
            ExprKind::Qualified { module, name } => (
                Expr {
                    kind: ExprKind::Ident(module.clone()),
                    pos: target.pos,
                },
                vec![Suffix::Field(name.clone())],
            ),
            ExprKind::Postfix(base, suffixes) => ((**base).clone(), suffixes.clone()),
            _ => return Ok((self.lower_expr(b, target, env)?, None)),
        };
        if suffixes.is_empty() || !suffixes.iter().all(is_access_suffix) {
            return Ok((self.lower_expr(b, target, env)?, None));
        }
        let mut current = self.lower_expr(b, &base, env)?;
        let mut slot_of_current = None;
        for suffix in &suffixes {
            let (slot, ty) = match (suffix, current.clone()) {
                (Suffix::Field(field), CVal::Struct(ptr, name)) => {
                    let layout = self
                        .structs
                        .get(&name)
                        .cloned()
                        .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                    let field_index = layout
                        .fields
                        .iter()
                        .position(|(field_name, _)| field_name == &field.name)
                        .ok_or_else(|| format!("'{}'-এ '{}' ফিল্ড নেই", name, field.name))?;
                    let offset = b.ins().iconst(self.ptr_ty, (8 + field_index * 8) as i64);
                    (
                        b.ins().iadd(ptr, offset),
                        layout.fields[field_index].1.clone(),
                    )
                }
                (Suffix::Index(ix, _), CVal::Arr(ptr, elem_ty)) => {
                    let ix = self.lower_expr_num(b, ix, env)?;
                    let get = self.module.declare_func_in_func(self.arr_get_ptr, b.func);
                    let call = b.ins().call(get, &[ptr, ix]);
                    let slot = b.inst_results(call)[0];
                    self.maybe_poll(b);
                    (slot, *elem_ty)
                }
                (Suffix::Index(ix, _), CVal::Map(ptr, _key_ty, val_ty)) => {
                    let key = self.lower_expr(b, ix, env)?;
                    let key_bits = self.map_key_bits(b, &key)?;
                    let slot = self.lower_map_find_slot(b, ptr, key_bits)?;
                    (slot, *val_ty)
                }
                (Suffix::TupleIndex(tuple_index, _), CVal::Tuple(ptr, items)) => {
                    let ty = items
                        .get(*tuple_index as usize)
                        .ok_or_else(|| format!("টাপল ইন্ডেক্স {} বাইরে", tuple_index))?
                        .clone();
                    let offset = b
                        .ins()
                        .iconst(self.ptr_ty, (8 + *tuple_index as usize * 8) as i64);
                    (b.ins().iadd(ptr, offset), ty)
                }
                (Suffix::TupleIndex(tuple_index, _), CVal::Struct(ptr, name)) => {
                    let layout = self
                        .structs
                        .get(&name)
                        .cloned()
                        .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                    let ty = layout
                        .fields
                        .get(*tuple_index as usize)
                        .ok_or_else(|| format!("টাপল ইন্ডেক্স {} বাইরে", tuple_index))?
                        .1
                        .clone();
                    let offset = b
                        .ins()
                        .iconst(self.ptr_ty, (8 + *tuple_index as usize * 8) as i64);
                    (b.ins().iadd(ptr, offset), ty)
                }
                (Suffix::Field(_), _) => {
                    return Err("M2 codegen: '.' শুধু struct-এ ব্যবহার করা যায়".into())
                }
                (Suffix::Index(..), _) => {
                    return Err("M2 codegen: '[]' শুধু array বা ম্যাপে ব্যবহার করা যায়".into())
                }
                (Suffix::TupleIndex(..), _) => {
                    return Err("M2 codegen: tuple index শুধু tuple-এ ব্যবহার করা যায়".into())
                }
                (Suffix::Call(..), _) => unreachable!("filtered out by is_access_suffix"),
            };
            current = self.load_cval(b, &ty, slot, 0);
            slot_of_current = Some(slot);
        }
        Ok((current, slot_of_current))
    }

    fn lower_postfix_assign(
        &mut self,
        b: &mut FunctionBuilder,
        base: &Expr,
        suffixes: &[Suffix],
        rhs: &Expr,
        env: &mut Env,
    ) -> Result<CVal, String> {
        if suffixes.is_empty() || !suffixes.iter().all(is_access_suffix) {
            return Err("M3 codegen: কল বা খালি postfix assignment target হতে পারে না".into());
        }

        let rv = self.lower_expr_for_binding(b, rhs, env)?;
        let (mut cur, mut current_slot) = self.access_chain_slot(b, base, env)?;
        let root_map_var = match (&base.kind, &cur) {
            (ExprKind::Ident(id), CVal::Map(..)) => env.lookup(&id.name).map(|sym| sym.var),
            _ => None,
        };

        for (index, suffix) in suffixes.iter().enumerate() {
            let is_last = index + 1 == suffixes.len();
            let (slot, ty) = match (suffix, cur) {
                (Suffix::Field(field), CVal::Struct(ptr, name)) => {
                    let layout = self
                        .structs
                        .get(&name)
                        .cloned()
                        .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                    let field_index = layout
                        .fields
                        .iter()
                        .position(|(field_name, _)| field_name == &field.name)
                        .ok_or_else(|| format!("'{}'-এ '{}' ফিল্ড নেই", name, field.name))?;
                    let offset = b.ins().iconst(self.ptr_ty, (8 + field_index * 8) as i64);
                    (
                        b.ins().iadd(ptr, offset),
                        layout.fields[field_index].1.clone(),
                    )
                }
                (Suffix::Index(ix, _), CVal::Arr(ptr, elem_ty)) => {
                    let ix = self.lower_expr_num(b, ix, env)?;
                    let get = self.module.declare_func_in_func(self.arr_get_ptr, b.func);
                    let call = b.ins().call(get, &[ptr, ix]);
                    let slot = b.inst_results(call)[0];
                    self.maybe_poll(b);
                    (slot, *elem_ty)
                }
                (Suffix::Index(ix, _), CVal::Map(ptr, _key_ty, val_ty)) => {
                    let key = self.lower_expr(b, ix, env)?;
                    let key_bits = self.map_key_bits(b, &key)?;
                    let slot = if is_last {
                        self.lower_map_set_slot(b, ptr, key_bits, current_slot, root_map_var)?
                    } else {
                        self.lower_map_find_slot(b, ptr, key_bits)?
                    };
                    (slot, *val_ty)
                }
                (Suffix::TupleIndex(tuple_index, _), CVal::Tuple(ptr, items)) => {
                    let ty = items
                        .get(*tuple_index as usize)
                        .ok_or_else(|| format!("টাপল ইন্ডেক্স {} বাইরে", tuple_index))?
                        .clone();
                    let offset = b
                        .ins()
                        .iconst(self.ptr_ty, (8 + *tuple_index as usize * 8) as i64);
                    (b.ins().iadd(ptr, offset), ty)
                }
                (Suffix::TupleIndex(tuple_index, _), CVal::Struct(ptr, name)) => {
                    let layout = self
                        .structs
                        .get(&name)
                        .cloned()
                        .ok_or_else(|| format!("অজানা struct '{}'", name))?;
                    let ty = layout
                        .fields
                        .get(*tuple_index as usize)
                        .ok_or_else(|| format!("টাপল ইন্ডেক্স {} বাইরে", tuple_index))?
                        .1
                        .clone();
                    let offset = b
                        .ins()
                        .iconst(self.ptr_ty, (8 + *tuple_index as usize * 8) as i64);
                    (b.ins().iadd(ptr, offset), ty)
                }
                (Suffix::Field(_), _) => {
                    return Err("M3 codegen: '.' assign শুধু struct-এ প্রযোজ্য".into())
                }
                (Suffix::Index(..), _) => {
                    return Err("M3 codegen: '[]' assign শুধু array বা ম্যাপে প্রযোজ্য".into())
                }
                (Suffix::TupleIndex(..), _) => {
                    return Err("M3 codegen: tuple index assign শুধু tuple-এ প্রযোজ্য".into())
                }
                (Suffix::Call(..), _) => unreachable!("filtered out by is_access_suffix"),
            };

            if is_last {
                if is_owning(&ty) {
                    let old = self.load_cval(b, &ty, slot, 0);
                    self.emit_decref(b, &ty, cval_value(&old))?;
                }
                self.store_cval(b, &rv, slot, 0);
                return Ok(rv);
            }

            cur = self.load_cval(b, &ty, slot, 0);
            current_slot = Some(slot);
        }

        unreachable!("non-empty suffix list always writes at its last element")
    }

    fn lower_map_set_slot(
        &mut self,
        b: &mut FunctionBuilder,
        map_ptr: Value,
        key_bits: Value,
        parent_slot: Option<Value>,
        root_var: Option<Variable>,
    ) -> Result<Value, String> {
        let out_slot =
            b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 0));
        let out_addr = b.ins().stack_addr(self.ptr_ty, out_slot, 0);
        let value_slot = self.call_rt(b, "kl_map_set_slot", &[map_ptr, key_bits, out_addr]);
        let updated_map = b
            .ins()
            .load(self.ptr_ty, MemFlagsData::trusted(), out_addr, 0);
        if let Some(parent_slot) = parent_slot {
            b.ins()
                .store(MemFlagsData::trusted(), updated_map, parent_slot, 0);
        } else if let Some(root_var) = root_var {
            b.def_var(root_var, updated_map);
        }
        Ok(value_slot)
    }

    fn lower_map_find_slot(
        &mut self,
        b: &mut FunctionBuilder,
        map_ptr: Value,
        key_bits: Value,
    ) -> Result<Value, String> {
        let slot = self.call_rt(b, "kl_map_find", &[map_ptr, key_bits]);
        let zero = b.ins().iconst(self.ptr_ty, 0);
        let found = b.ins().icmp(IntCC::NotEqual, slot, zero);
        let ok_blk = b.create_block();
        let bad_blk = b.create_block();
        let merge_blk = b.create_block();
        b.append_block_param(merge_blk, self.ptr_ty);
        b.ins().brif(found, ok_blk, &[], bad_blk, &[]);

        b.switch_to_block(bad_blk);
        b.seal_block(bad_blk);
        self.call_rt_void(b, "kl_map_missing_key", &[]);
        let scratch = self.call_rt(b, "kl_err_scratch", &[]);
        b.ins().jump(merge_blk, &[BlockArg::Value(scratch)]);

        b.switch_to_block(ok_blk);
        b.seal_block(ok_blk);
        b.ins().jump(merge_blk, &[BlockArg::Value(slot)]);

        b.switch_to_block(merge_blk);
        b.seal_block(merge_blk);
        Ok(b.block_params(merge_blk)[0])
    }

    fn lower_expr_bool(
        &mut self,
        b: &mut FunctionBuilder,
        e: &Expr,
        env: &mut Env,
    ) -> Result<Value, String> {
        match self.lower_expr(b, e, env)? {
            CVal::Bool(v) => Ok(v),
            _ => Err("M2 codegen: শর্ত অবশ্যই 'বুলিয়ান' টাইপ হতে হবে".into()),
        }
    }

    fn lower_expr_num(
        &mut self,
        b: &mut FunctionBuilder,
        e: &Expr,
        env: &mut Env,
    ) -> Result<Value, String> {
        match self.lower_expr(b, e, env)? {
            CVal::Num(v) => Ok(v),
            _ => Err("M2 codegen: এখানে 'সংখ্যা' টাইপ প্রত্যাশিত".into()),
        }
    }

    fn lower_expr_dec(
        &mut self,
        b: &mut FunctionBuilder,
        e: &Expr,
        env: &mut Env,
    ) -> Result<Value, String> {
        match self.lower_expr(b, e, env)? {
            CVal::Dec(v) => Ok(v),
            _ => Err("M3 codegen: এখানে 'দশমিক' টাইপ প্রত্যাশিত".into()),
        }
    }

    /// f64 -> i64, saturating on overflow and mapping NaN to `0` rather than
    /// trapping — the behaviour `kl_math_floor`/`kl_math_ceil` got for free
    /// from Rust's `as i64`, reproduced here via Cranelift's saturating
    /// conversion opcode now that those two callers emit `floor`/`ceil`
    /// inline instead of going through the runtime call.
    fn dec_sat_to_num(&mut self, b: &mut FunctionBuilder, v: Value) -> Value {
        b.ins().fcvt_to_sint_sat(types::I64, v)
    }

    fn lower_expr_txt(
        &mut self,
        b: &mut FunctionBuilder,
        e: &Expr,
        env: &mut Env,
    ) -> Result<Value, String> {
        match self.lower_expr(b, e, env)? {
            CVal::Txt(v) => Ok(v),
            _ => Err("M3 codegen: এখানে 'লেখা' টাইপ প্রত্যাশিত".into()),
        }
    }

    fn lower_expr_arr(
        &mut self,
        b: &mut FunctionBuilder,
        e: &Expr,
        env: &mut Env,
    ) -> Result<Value, String> {
        match self.lower_expr(b, e, env)? {
            CVal::Arr(v, _) => Ok(v),
            _ => Err("M3 codegen: এখানে array টাইপ প্রত্যাশিত".into()),
        }
    }

    fn lower_stdlib_call(
        &mut self,
        b: &mut FunctionBuilder,
        module: &str,
        item: &str,
        args: &[Expr],
        env: &mut Env,
    ) -> Result<CVal, String> {
        // Not necessarily stdlib — a package's functions were merged into
        // `self.funcs` under a mangled `"প্যাকেজ::ফাংশন"` key (see
        // `resolve_user_modules`), and every `Qualified{module,name}` call
        // reaches here unconditionally (unlike sema/interp, this backend has
        // no separate `"::"`-split dispatcher). Package calls compile like
        // any other user function — `lower_call` already does exactly that
        // given the mangled name, no new codegen needed.
        let mangled = format!("{module}::{item}");
        if self.funcs.contains_key(&mangled) {
            return self.lower_call(b, &mangled, args, env);
        }
        macro_rules! dec1 {
            ($rt:expr) => {{
                let a = self.lower_expr_dec(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, $rt, &[a])))
            }};
        }
        macro_rules! dec1_num {
            ($rt:expr) => {{
                let a = self.lower_expr_dec(b, &args[0], env)?;
                Ok(CVal::Num(self.call_rt(b, $rt, &[a])))
            }};
        }
        macro_rules! txt1_txt {
            ($rt:expr) => {{
                let a = self.lower_expr_txt(b, &args[0], env)?;
                Ok(CVal::Txt(self.call_rt(b, $rt, &[a])))
            }};
        }
        match (module, item) {
            // `পরম_মান`(দশমিক)/`ফ্লোর`/`সিলিং`/`সর্বনিম্ন`(সংখ্যা)/`সর্বোচ্চ`
            // (সংখ্যা) below emit a single Cranelift IR opcode (`fabs`,
            // `floor`, `ceil`, `smin`, `smax`) instead of a `call_rt` FFI hop
            // through the runtime crate — each lowers to one hardware
            // instruction (andps, roundsd, ...) with behaviour identical to
            // the Rust the runtime call used to run. Three things that look
            // like the same opportunity deliberately are NOT inlined this
            // way:
            //   - `বর্গমূল` needs the negative-input domain check `fail()`s
            //     on (see `kl_math_sqrt`), so it stays a runtime call.
            //   - `রাউন্ডঅফ`'s Cranelift equivalent (`nearest`) is
            //     round-half-to-even, but `kl_math_round` is round-half-
            //     away-from-zero (Rust's `f64::round`) — inlining would
            //     silently flip ties like ২.৫ from ৩ to ২.
            //   - `সর্বনিম্ন`/`সর্বোচ্চ` on দশমিক stay `kl_math_min_f`/
            //     `kl_math_max_f` (Rust's `f64::min`/`max`, which return the
            //     non-NaN operand): Cranelift's `fmin`/`fmax` use the
            //     WebAssembly rule of propagating NaN instead, which is the
            //     opposite behaviour whenever one argument is NaN.
            ("গণিত", "বর্গমূল") => {
                let a = self.lower_expr_dec(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_math_sqrt", &[a])))
            }
            ("গণিত", "ঘনমূল") => dec1!("kl_math_cbrt"),
            ("গণিত", "এক্সপ") => dec1!("kl_math_exp"),
            ("গণিত", "ফ্লোর") => {
                let a = self.lower_expr_dec(b, &args[0], env)?;
                let f = b.ins().floor(a);
                Ok(CVal::Num(self.dec_sat_to_num(b, f)))
            }
            ("গণিত", "সিলিং") => {
                let a = self.lower_expr_dec(b, &args[0], env)?;
                let c = b.ins().ceil(a);
                Ok(CVal::Num(self.dec_sat_to_num(b, c)))
            }
            ("গণিত", "রাউন্ডঅফ") => dec1_num!("kl_math_round"),
            ("গণিত", "ট্রাংক") => dec1_num!("kl_math_trunc"),
            ("গণিত", "দশমিক_রাউন্ড") => {
                let x = self.lower_expr_dec(b, &args[0], env)?;
                let digits = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_math_round_to", &[x, digits])))
            }
            ("গণিত", "সাইন") => dec1!("kl_math_sin"),
            ("গণিত", "কোসাইন") => dec1!("kl_math_cos"),
            ("গণিত", "ট্যান") => dec1!("kl_math_tan"),
            ("গণিত", "হাইপারবোলিক_সাইন") => {
                dec1!("kl_math_sinh")
            }
            ("গণিত", "হাইপারবোলিক_কোসাইন") => {
                dec1!("kl_math_cosh")
            }
            ("গণিত", "হাইপারবোলিক_ট্যান") => {
                dec1!("kl_math_tanh")
            }
            ("গণিত", "আর্কসাইন") => dec1!("kl_math_asin"),
            ("গণিত", "আর্কোকোসাইন") => dec1!("kl_math_acos"),
            ("গণিত", "আর্কট্যান") => dec1!("kl_math_atan"),
            ("গণিত", "আর্কট্যান২") => {
                let y = self.lower_expr_dec(b, &args[0], env)?;
                let x = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_math_atan2", &[y, x])))
            }
            ("গণিত", "হাইপো") => {
                let a = self.lower_expr_dec(b, &args[0], env)?;
                let c = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_math_hypot", &[a, c])))
            }
            // Pure arithmetic on a constant — no libm call needed, unlike
            // the trig functions themselves.
            ("গণিত", "রেডিয়ানে") => {
                let a = self.lower_expr_dec(b, &args[0], env)?;
                let k = b.ins().f64const(std::f64::consts::PI / 180.0);
                Ok(CVal::Dec(b.ins().fmul(a, k)))
            }
            ("গণিত", "ডিগ্রিতে") => {
                let a = self.lower_expr_dec(b, &args[0], env)?;
                let k = b.ins().f64const(180.0 / std::f64::consts::PI);
                Ok(CVal::Dec(b.ins().fmul(a, k)))
            }
            ("গণিত", "রৈখিক_ইন্টারপোলেশন") => {
                let a = self.lower_expr_dec(b, &args[0], env)?;
                let bb = self.lower_expr_dec(b, &args[1], env)?;
                let t = self.lower_expr_dec(b, &args[2], env)?;
                let diff = b.ins().fsub(bb, a);
                let scaled = b.ins().fmul(diff, t);
                Ok(CVal::Dec(b.ins().fadd(a, scaled)))
            }
            ("গণিত", "লগ") => dec1!("kl_math_log10"),
            ("গণিত", "লন") => dec1!("kl_math_ln"),
            ("গণিত", "লগবেস") => {
                let x = self.lower_expr_dec(b, &args[0], env)?;
                let base = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_math_log_base", &[x, base])))
            }
            ("গণিত", "গসাগু") => {
                let a = self.lower_expr_num(b, &args[0], env)?;
                let c = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_math_gcd", &[a, c])))
            }
            ("গণিত", "লসাগু") => {
                let a = self.lower_expr_num(b, &args[0], env)?;
                let c = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_math_lcm", &[a, c])))
            }
            ("গণিত", "ফ্যাক্টোরিয়াল") => {
                let a = self.lower_expr_num(b, &args[0], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_math_factorial", &[a])))
            }
            ("গণিত", "সমাবেশ") => {
                let a = self.lower_expr_num(b, &args[0], env)?;
                let c = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_math_ncr", &[a, c])))
            }
            ("গণিত", "বিন্যাস") => {
                let a = self.lower_expr_num(b, &args[0], env)?;
                let c = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_math_npr", &[a, c])))
            }
            ("গণিত", "ঘাত") => {
                let a = self.lower_expr_dec(b, &args[0], env)?;
                let c = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_math_pow", &[a, c])))
            }
            // `পরম_মান`, `চিহ্ন`, `সর্বনিম্ন` and `সর্বোচ্চ` take সংখ্যা or
            // দশমিক. Sema has already established that every argument
            // agrees, so lowering the first one decides which path to take.
            ("গণিত", "পরম_মান") => match self.lower_expr(b, &args[0], env)? {
                CVal::Dec(x) => Ok(CVal::Dec(b.ins().fabs(x))),
                CVal::Num(x) => Ok(CVal::Num(self.call_rt(b, "kl_math_abs", &[x]))),
                _ => Err("M3 codegen: 'গণিত.পরম_মান'-এ 'সংখ্যা' বা 'দশমিক' দরকার".into()),
            },
            ("গণিত", "চিহ্ন") => match self.lower_expr(b, &args[0], env)? {
                CVal::Dec(x) => Ok(CVal::Dec(self.call_rt(b, "kl_math_sign_f", &[x]))),
                CVal::Num(x) => Ok(CVal::Num(self.call_rt(b, "kl_math_sign_i", &[x]))),
                _ => Err("M3 codegen: 'গণিত.চিহ্ন'-এ 'সংখ্যা' বা 'দশমিক' দরকার".into()),
            },
            ("গণিত", "সর্বনিম্ন") | ("গণিত", "সর্বোচ্চ") =>
            {
                let lo = item == "সর্বনিম্ন";
                match self.lower_expr(b, &args[0], env)? {
                    CVal::Dec(a) => {
                        let c = self.lower_expr_dec(b, &args[1], env)?;
                        let f = if lo { "kl_math_min_f" } else { "kl_math_max_f" };
                        Ok(CVal::Dec(self.call_rt(b, f, &[a, c])))
                    }
                    CVal::Num(a) => {
                        let c = self.lower_expr_num(b, &args[1], env)?;
                        let r = if lo {
                            b.ins().smin(a, c)
                        } else {
                            b.ins().smax(a, c)
                        };
                        Ok(CVal::Num(r))
                    }
                    _ => Err("M3 codegen: 'গণিত.সর্বনিম্ন/সর্বোচ্চ'-এ 'সংখ্যা' বা 'দশমিক' দরকার".into()),
                }
            }
            // `x.max(lo).min(hi)`, decomposed into the same building blocks
            // as `সর্বনিম্ন`/`সর্বোচ্চ` just above — inline `smin`/`smax` for
            // সংখ্যা, `kl_math_min_f`/`kl_math_max_f` for দশমিক (no new
            // runtime function needed either way).
            ("গণিত", "সীমাবদ্ধ") => {
                match self.lower_expr(b, &args[0], env)? {
                    CVal::Dec(x) => {
                        let lo = self.lower_expr_dec(b, &args[1], env)?;
                        let hi = self.lower_expr_dec(b, &args[2], env)?;
                        let clamped_lo = self.call_rt(b, "kl_math_max_f", &[x, lo]);
                        Ok(CVal::Dec(self.call_rt(
                            b,
                            "kl_math_min_f",
                            &[clamped_lo, hi],
                        )))
                    }
                    CVal::Num(x) => {
                        let lo = self.lower_expr_num(b, &args[1], env)?;
                        let hi = self.lower_expr_num(b, &args[2], env)?;
                        let clamped_lo = b.ins().smax(x, lo);
                        Ok(CVal::Num(b.ins().smin(clamped_lo, hi)))
                    }
                    _ => Err("M3 codegen: 'গণিত.সীমাবদ্ধ'-এ 'সংখ্যা' বা 'দশমিক' দরকার".into()),
                }
            }

            ("লেখা", "বড়হাতের") => txt1_txt!("kl_str_upper"),
            ("লেখা", "ছোটহাতের") => txt1_txt!("kl_str_lower"),
            ("লেখা", "ছাঁটো") => txt1_txt!("kl_str_trim"),
            ("লেখা", "স্প্লিট") => {
                let a = self.lower_expr_txt(b, &args[0], env)?;
                let sep = self.lower_expr_txt(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_str_split", &[a, sep]),
                    Box::new(Ty::Txt),
                ))
            }
            ("লেখা", "জুড়াও") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let sep = self.lower_expr_txt(b, &args[1], env)?;
                Ok(CVal::Txt(self.call_rt(b, "kl_str_join", &[a, sep])))
            }
            ("লেখা", "বদলাও") => {
                let a = self.lower_expr_txt(b, &args[0], env)?;
                let from = self.lower_expr_txt(b, &args[1], env)?;
                let to = self.lower_expr_txt(b, &args[2], env)?;
                Ok(CVal::Txt(self.call_rt(b, "kl_str_replace", &[a, from, to])))
            }
            ("লেখা", "খুঁজো") => {
                let a = self.lower_expr_txt(b, &args[0], env)?;
                let n = self.lower_expr_txt(b, &args[1], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_str_find", &[a, n])))
            }
            // `স্লাইস(s, start, len)` — Kolom-facing contract is length-based
            // (matches the interpreter and docs/language.md), but the
            // runtime primitive `kl_str_slice(p, start, end)` is an
            // end-index-based substring — a reasonable, unrelated low-level
            // op in its own right, not itself wrong. This backend used to
            // pass the Kolom-level `len` straight through as `kl_str_slice`'s
            // `end`, silently reinterpreting "length" as "end index"
            // whenever `start != 0` (the two coincide exactly when
            // `start == 0`, which is why no existing golden fixture — all of
            // which slice from index ০ — ever caught this). Computing
            // `end = start + len` here, once, keeps `kl_str_slice` itself
            // untouched and correct for any future caller that wants an
            // end-index slice directly.
            ("লেখা", "স্লাইস") => {
                let a = self.lower_expr_txt(b, &args[0], env)?;
                let start = self.lower_expr_num(b, &args[1], env)?;
                let len = self.lower_expr_num(b, &args[2], env)?;
                let end = b.ins().iadd(start, len);
                Ok(CVal::Txt(self.call_rt(b, "kl_str_slice", &[a, start, end])))
            }
            ("লেখা", "শুরুতে_আছে") => {
                let a = self.lower_expr_txt(b, &args[0], env)?;
                let pre = self.lower_expr_txt(b, &args[1], env)?;
                Ok(CVal::Bool(self.call_rt(b, "kl_str_starts_with", &[a, pre])))
            }
            ("লেখা", "শেষে_আছে") => {
                let a = self.lower_expr_txt(b, &args[0], env)?;
                let suf = self.lower_expr_txt(b, &args[1], env)?;
                Ok(CVal::Bool(self.call_rt(b, "kl_str_ends_with", &[a, suf])))
            }
            ("লেখা", "ধারণ_করে") => {
                let a = self.lower_expr_txt(b, &args[0], env)?;
                let sub = self.lower_expr_txt(b, &args[1], env)?;
                Ok(CVal::Bool(self.call_rt(b, "kl_str_contains", &[a, sub])))
            }
            ("লেখা", "পুনরাবৃত্তি") => {
                let a = self.lower_expr_txt(b, &args[0], env)?;
                let n = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Txt(self.call_rt(b, "kl_str_repeat", &[a, n])))
            }
            ("লেখা", "উল্টানো") => txt1_txt!("kl_str_reverse"),

            ("ফাইল", "লেখো") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                let c = self.lower_expr_txt(b, &args[1], env)?;
                self.call_rt_void(b, "kl_io_write_file", &[p, c]);
                Ok(CVal::Void)
            }
            ("ফাইল", "এপেন্ড") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                let c = self.lower_expr_txt(b, &args[1], env)?;
                self.call_rt_void(b, "kl_io_append_file", &[p, c]);
                Ok(CVal::Void)
            }
            ("ফাইল", "পড়ো") => txt1_txt!("kl_io_read_file"),
            ("ফাইল", "লাইন_তালিকা") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_io_read_lines", &[p]),
                    Box::new(Ty::Txt),
                ))
            }

            ("র‍্যান্ডম", "বীজ") => {
                let s = self.lower_expr_num(b, &args[0], env)?;
                self.call_rt_void(b, "kl_rand_seed", &[s]);
                Ok(CVal::Void)
            }
            ("র‍্যান্ডম", "সংখ্যা") => {
                Ok(CVal::Num(self.call_rt(b, "kl_rand_num", &[])))
            }
            ("র‍্যান্ডম", "দশমিক") => {
                Ok(CVal::Dec(self.call_rt(b, "kl_rand_dec", &[])))
            }
            ("র‍্যান্ডম", "মধ্যে") => {
                let lo = self.lower_expr_num(b, &args[0], env)?;
                let hi = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_rand_between", &[lo, hi])))
            }
            // Same load path as ordinary `arr[i]` indexing (`apply_index`
            // below) with a runtime-computed index instead of a lowered
            // `Expr` — an empty array (`len - ১ == -১`) makes
            // `kl_rand_between` return `০`, which `kl_arr_get_ptr` then
            // answers with the same catchable out-of-range failure ordinary
            // `arr[০]` indexing on an empty array would give.
            ("র‍্যান্ডম", "এলোমেলো_পছন্দ") => {
                match self.lower_expr(b, &args[0], env)? {
                    CVal::Arr(ptr, elem_ty) => {
                        let lenf = self.module.declare_func_in_func(self.arr_len, b.func);
                        let len_call = b.ins().call(lenf, &[ptr]);
                        let len = b.inst_results(len_call)[0];
                        let last = b.ins().iadd_imm_s(len, -1);
                        let zero = b.ins().iconst(types::I64, 0);
                        let idx = self.call_rt(b, "kl_rand_between", &[zero, last]);
                        let getf = self.module.declare_func_in_func(self.arr_get_ptr, b.func);
                        let get_call = b.ins().call(getf, &[ptr, idx]);
                        let addr = b.inst_results(get_call)[0];
                        self.maybe_poll(b);
                        Ok(self.load_cval(b, &elem_ty, addr, 0))
                    }
                    _ => Err("M3 codegen: 'র‍্যান্ডম.এলোমেলো_পছন্দ'-এ একটি অ্যারে দরকার".into()),
                }
            }
            ("র‍্যান্ডম", "এলোমেলো_মিশ্রণ") => {
                match self.lower_expr(b, &args[0], env)? {
                    CVal::Arr(ptr, elem_ty) => Ok(CVal::Arr(
                        self.call_rt(b, "kl_arr_shuffle", &[ptr]),
                        elem_ty,
                    )),
                    _ => Err("M3 codegen: 'র‍্যান্ডম.এলোমেলো_মিশ্রণ'-এ একটি অ্যারে দরকার".into()),
                }
            }

            ("ফাইলসিস্টেম", "ফাইল_আছে") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                Ok(CVal::Bool(self.call_rt(b, "kl_fs_exists", &[p])))
            }
            ("ফাইলসিস্টেম", "ডিরেক্টরি_আছে") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                Ok(CVal::Bool(self.call_rt(b, "kl_fs_dir_exists", &[p])))
            }
            ("ফাইলসিস্টেম", "ডিরেক্টরি_বানাও") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                self.call_rt_void(b, "kl_fs_mkdir", &[p]);
                Ok(CVal::Void)
            }
            ("ফাইলসিস্টেম", "মুছো") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                self.call_rt_void(b, "kl_fs_remove", &[p]);
                Ok(CVal::Void)
            }
            ("ফাইলসিস্টেম", "ডিরেক্টরি_মুছো") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                self.call_rt_void(b, "kl_fs_rmdir_all", &[p]);
                Ok(CVal::Void)
            }
            ("ফাইলসিস্টেম", "তালিকা") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_fs_list", &[p]),
                    Box::new(Ty::Txt),
                ))
            }
            ("ফাইলসিস্টেম", "কপি") => {
                let s = self.lower_expr_txt(b, &args[0], env)?;
                let d = self.lower_expr_txt(b, &args[1], env)?;
                self.call_rt_void(b, "kl_fs_copy", &[s, d]);
                Ok(CVal::Void)
            }
            ("ফাইলসিস্টেম", "ডিরেক্টরি_কপি") => {
                let s = self.lower_expr_txt(b, &args[0], env)?;
                let d = self.lower_expr_txt(b, &args[1], env)?;
                self.call_rt_void(b, "kl_fs_copy_dir_all", &[s, d]);
                Ok(CVal::Void)
            }
            ("ফাইলসিস্টেম", "সরাও") => {
                let s = self.lower_expr_txt(b, &args[0], env)?;
                let d = self.lower_expr_txt(b, &args[1], env)?;
                self.call_rt_void(b, "kl_fs_rename", &[s, d]);
                Ok(CVal::Void)
            }
            ("ফাইলসিস্টেম", "আকার") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_fs_size", &[p])))
            }
            ("ফাইলসিস্টেম", "পরিবর্তনের_সময়") => {
                let p = self.lower_expr_txt(b, &args[0], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_fs_mtime_ms", &[p])))
            }
            ("ফাইলসিস্টেম", "বর্তমান_ডিরেক্টরি") => {
                Ok(CVal::Txt(self.call_rt(b, "kl_fs_cwd", &[])))
            }

            ("পাথ", "জোড়ো") => {
                let a = self.lower_expr_txt(b, &args[0], env)?;
                let c = self.lower_expr_txt(b, &args[1], env)?;
                Ok(CVal::Txt(self.call_rt(b, "kl_path_join", &[a, c])))
            }
            ("পাথ", "ফাইলনাম") => txt1_txt!("kl_path_basename"),
            ("পাথ", "ডিরেক্টরিনাম") => txt1_txt!("kl_path_dirname"),
            ("পাথ", "এক্সটেনশন") => txt1_txt!("kl_path_extension"),
            ("পাথ", "পরম_পাথ") => txt1_txt!("kl_path_abs"),

            ("জেসন", "বৈধ") => {
                let t = self.lower_expr_txt(b, &args[0], env)?;
                Ok(CVal::Bool(self.call_rt(b, "kl_json_valid", &[t])))
            }
            ("জেসন", "বের_হও") => txt1_txt!("kl_json_escape"),
            ("জেসন", "লেখা_বের_করো") => {
                let t = self.lower_expr_txt(b, &args[0], env)?;
                let k = self.lower_expr_txt(b, &args[1], env)?;
                Ok(CVal::Txt(self.call_rt(b, "kl_json_get_str", &[t, k])))
            }
            ("জেসন", "সংখ্যা_বের_করো") => {
                let t = self.lower_expr_txt(b, &args[0], env)?;
                let k = self.lower_expr_txt(b, &args[1], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_json_get_num", &[t, k])))
            }

            ("গ্রাফিক্স", "রঙ") => {
                let r = self.lower_expr_num(b, &args[0], env)?;
                let g = self.lower_expr_num(b, &args[1], env)?;
                let bl = self.lower_expr_num(b, &args[2], env)?;
                self.call_rt_void(b, "kl_g_color", &[r, g, bl]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "বিন্দু") => {
                let x = self.lower_expr_num(b, &args[0], env)?;
                let y = self.lower_expr_num(b, &args[1], env)?;
                self.call_rt_void(b, "kl_g_pixel", &[x, y]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "রেখা") => {
                let a0 = self.lower_expr_num(b, &args[0], env)?;
                let a1 = self.lower_expr_num(b, &args[1], env)?;
                let a2 = self.lower_expr_num(b, &args[2], env)?;
                let a3 = self.lower_expr_num(b, &args[3], env)?;
                self.call_rt_void(b, "kl_g_line", &[a0, a1, a2, a3]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "আয়ত") | ("গ্রাফিক্স", "ভরাট_আয়ত") =>
            {
                let a0 = self.lower_expr_num(b, &args[0], env)?;
                let a1 = self.lower_expr_num(b, &args[1], env)?;
                let a2 = self.lower_expr_num(b, &args[2], env)?;
                let a3 = self.lower_expr_num(b, &args[3], env)?;
                let rt = if item == "আয়ত" {
                    "kl_g_rect"
                } else {
                    "kl_g_fillrect"
                };
                self.call_rt_void(b, rt, &[a0, a1, a2, a3]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "বৃত্ত") | ("গ্রাফিক্স", "ভরাট_বৃত্ত") =>
            {
                let a0 = self.lower_expr_num(b, &args[0], env)?;
                let a1 = self.lower_expr_num(b, &args[1], env)?;
                let a2 = self.lower_expr_num(b, &args[2], env)?;
                let rt = if item == "বৃত্ত" {
                    "kl_g_circle"
                } else {
                    "kl_g_fillcircle"
                };
                self.call_rt_void(b, rt, &[a0, a1, a2]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "লেখা") => {
                let x = self.lower_expr_num(b, &args[0], env)?;
                let y = self.lower_expr_num(b, &args[1], env)?;
                let t = self.lower_expr_txt(b, &args[2], env)?;
                self.call_rt_void(b, "kl_g_text", &[x, y, t]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "ফন্ট") => {
                let name = self.lower_expr_txt(b, &args[0], env)?;
                let size = self.lower_expr_num(b, &args[1], env)?;
                self.call_rt_void(b, "kl_g_font", &[name, size]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "উপবৃত্ত") | ("গ্রাফিক্স", "ভরাট_উপবৃত্ত") =>
            {
                let cx = self.lower_expr_num(b, &args[0], env)?;
                let cy = self.lower_expr_num(b, &args[1], env)?;
                let rx = self.lower_expr_num(b, &args[2], env)?;
                let ry = self.lower_expr_num(b, &args[3], env)?;
                let rt = if item == "উপবৃত্ত" {
                    "kl_g_ellipse"
                } else {
                    "kl_g_fillellipse"
                };
                self.call_rt_void(b, rt, &[cx, cy, rx, ry]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "আর্ক") | ("গ্রাফিক্স", "সেক্টর") | ("গ্রাফিক্স", "ভরাট_সেক্টর") =>
            {
                let cx = self.lower_expr_num(b, &args[0], env)?;
                let cy = self.lower_expr_num(b, &args[1], env)?;
                let r = self.lower_expr_num(b, &args[2], env)?;
                let start = self.lower_expr_num(b, &args[3], env)?;
                let end = self.lower_expr_num(b, &args[4], env)?;
                let rt = match item {
                    "আর্ক" => "kl_g_arc",
                    "সেক্টর" => "kl_g_sector",
                    _ => "kl_g_fillsector",
                };
                self.call_rt_void(b, rt, &[cx, cy, r, start, end]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "পথ") | ("গ্রাফিক্স", "বহুভুজ") | ("গ্রাফিক্স", "ভরাট_বহুভুজ") =>
            {
                let pts = self.lower_expr_arr(b, &args[0], env)?;
                let rt = match item {
                    "পথ" => "kl_g_path",
                    "বহুভুজ" => "kl_g_polygon",
                    _ => "kl_g_fillpolygon",
                };
                self.call_rt_void(b, rt, &[pts]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "টিক") => {
                let ms = self.lower_expr_num(b, &args[0], env)?;
                let ExprKind::Ident(id) = &args[1].kind else {
                    return Err("M4 codegen: গ্রাফিক্স.টিক()-এর হ্যান্ডলার একটি ফাংশনের নাম হতে হবে".into());
                };
                let info = self
                    .funcs
                    .get(&id.name)
                    .cloned()
                    .ok_or_else(|| format!("অজানা ফাংশন '{}'", id.name))?;
                let fref = self.module.declare_func_in_func(info.id, b.func);
                let addr = b.ins().func_addr(self.ptr_ty, fref);
                self.call_rt_void(b, "kl_ui_tick", &[ms, addr]);
                Ok(CVal::Void)
            }
            ("গ্রাফিক্স", "কী_চাপা_আছে") => {
                let vk = self.lower_expr_num(b, &args[0], env)?;
                Ok(CVal::Bool(self.call_rt(b, "kl_input_key_down", &[vk])))
            }
            ("গ্রাফিক্স", "কী_চাপা_হলো") => {
                let vk = self.lower_expr_num(b, &args[0], env)?;
                Ok(CVal::Bool(self.call_rt(b, "kl_input_key_pressed", &[vk])))
            }
            ("গ্রাফিক্স", "মাউস_x") => {
                Ok(CVal::Num(self.call_rt(b, "kl_input_mouse_x", &[])))
            }
            ("গ্রাফিক্স", "মাউস_y") => {
                Ok(CVal::Num(self.call_rt(b, "kl_input_mouse_y", &[])))
            }
            ("গ্রাফিক্স", "মাউস_চাপা_আছে") => {
                let btn = self.lower_expr_num(b, &args[0], env)?;
                Ok(CVal::Bool(self.call_rt(b, "kl_input_mouse_down", &[btn])))
            }
            ("গ্রাফিক্স", "মাউস_ক্লিক_হলো") => {
                let btn = self.lower_expr_num(b, &args[0], env)?;
                Ok(CVal::Bool(self.call_rt(
                    b,
                    "kl_input_mouse_pressed",
                    &[btn],
                )))
            }

            // নেটওয়ার্ক — TCP client. Sockets live in a registry inside
            // kolom-runtime; Kolom sees only integer handles.
            ("নেটওয়ার্ক", "কানেক্ট") => {
                let host = self.lower_expr_txt(b, &args[0], env)?;
                let port = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Num(self.call_rt(b, "kl_net_connect", &[host, port])))
            }
            ("নেটওয়ার্ক", "সেন্ড") => {
                let h = self.lower_expr_num(b, &args[0], env)?;
                let data = self.lower_expr_txt(b, &args[1], env)?;
                self.call_rt_void(b, "kl_net_send", &[h, data]);
                Ok(CVal::Void)
            }
            ("নেটওয়ার্ক", "রিসিভ") => {
                let h = self.lower_expr_num(b, &args[0], env)?;
                let max = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Txt(self.call_rt(b, "kl_net_recv", &[h, max])))
            }
            ("নেটওয়ার্ক", "ক্লোজ") => {
                let h = self.lower_expr_num(b, &args[0], env)?;
                self.call_rt_void(b, "kl_net_close", &[h]);
                Ok(CVal::Void)
            }

            // ম্যাট্রিক্স — ভেক্টর = দশমিক[], ম্যাট্রিক্স = দশমিক[][]। Sema
            // already checked shapes/arity statically where it can (element
            // type, arg count); dimension-agreement (equal lengths, square,
            // invertible, ...) can only be known at runtime, so those checks
            // and their `চেষ্টা/ধরো`-catchable errors live in kolom-runtime
            // (see FALLIBLE_RT above) — same split as file/network I/O.
            ("ম্যাট্রিক্স", "ভেক্টর_যোগ") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let c = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_vec_add", &[a, c]),
                    Box::new(Ty::Dec),
                ))
            }
            ("ম্যাট্রিক্স", "ভেক্টর_বিয়োগ") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let c = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_vec_sub", &[a, c]),
                    Box::new(Ty::Dec),
                ))
            }
            ("ম্যাট্রিক্স", "ভেক্টর_স্কেল") => {
                let v = self.lower_expr_arr(b, &args[0], env)?;
                let k = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_vec_scale", &[v, k]),
                    Box::new(Ty::Dec),
                ))
            }
            ("ম্যাট্রিক্স", "ডট") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let c = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_mat_dot", &[a, c])))
            }
            ("ম্যাট্রিক্স", "ক্রস") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let c = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_cross", &[a, c]),
                    Box::new(Ty::Dec),
                ))
            }
            ("ম্যাট্রিক্স", "নর্ম") => {
                let v = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_mat_norm", &[v])))
            }
            ("ম্যাট্রিক্স", "যোগ") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let c = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_add", &[a, c]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }
            ("ম্যাট্রিক্স", "বিয়োগ") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let c = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_sub", &[a, c]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }
            ("ম্যাট্রিক্স", "স্কেল") => {
                let m = self.lower_expr_arr(b, &args[0], env)?;
                let k = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_scale", &[m, k]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }
            ("ম্যাট্রিক্স", "গুণ") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let c = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_mul", &[a, c]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }
            ("ম্যাট্রিক্স", "ভেক্টর_গুণ") => {
                let m = self.lower_expr_arr(b, &args[0], env)?;
                let v = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_vec_mul", &[m, v]),
                    Box::new(Ty::Dec),
                ))
            }
            ("ম্যাট্রিক্স", "ট্রান্সপোজ") => {
                let m = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_transpose", &[m]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }
            ("ম্যাট্রিক্স", "নির্ণায়ক") => {
                let m = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_mat_det", &[m])))
            }
            ("ম্যাট্রিক্স", "ট্রেস") => {
                let m = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_mat_trace", &[m])))
            }
            ("ম্যাট্রিক্স", "বিপরীত") => {
                let m = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_inv", &[m]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }
            ("ম্যাট্রিক্স", "অভেদক") => {
                let n = self.lower_expr_num(b, &args[0], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_identity", &[n]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }
            ("ম্যাট্রিক্স", "শূন্য_ম্যাট্রিক্স") =>
            {
                let rows = self.lower_expr_num(b, &args[0], env)?;
                let cols = self.lower_expr_num(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_mat_zeros", &[rows, cols]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }

            // জ্যামিতি — বিন্দু = দশমিক[] ([x, y]), বহুভুজ = দশমিক[][]
            ("জ্যামিতি", "দূরত্ব") => {
                let x1 = self.lower_expr_dec(b, &args[0], env)?;
                let y1 = self.lower_expr_dec(b, &args[1], env)?;
                let x2 = self.lower_expr_dec(b, &args[2], env)?;
                let y2 = self.lower_expr_dec(b, &args[3], env)?;
                Ok(CVal::Dec(self.call_rt(
                    b,
                    "kl_geo_distance",
                    &[x1, y1, x2, y2],
                )))
            }
            ("জ্যামিতি", "কোণ") => {
                let x1 = self.lower_expr_dec(b, &args[0], env)?;
                let y1 = self.lower_expr_dec(b, &args[1], env)?;
                let x2 = self.lower_expr_dec(b, &args[2], env)?;
                let y2 = self.lower_expr_dec(b, &args[3], env)?;
                Ok(CVal::Dec(self.call_rt(
                    b,
                    "kl_geo_angle",
                    &[x1, y1, x2, y2],
                )))
            }
            ("জ্যামিতি", "ঘোরানো") => {
                let x = self.lower_expr_dec(b, &args[0], env)?;
                let y = self.lower_expr_dec(b, &args[1], env)?;
                let cx = self.lower_expr_dec(b, &args[2], env)?;
                let cy = self.lower_expr_dec(b, &args[3], env)?;
                let angle = self.lower_expr_dec(b, &args[4], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_geo_rotate", &[x, y, cx, cy, angle]),
                    Box::new(Ty::Dec),
                ))
            }
            ("জ্যামিতি", "বৃত্তের_ক্ষেত্রফল") => {
                let r = self.lower_expr_dec(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_geo_circle_area", &[r])))
            }
            ("জ্যামিতি", "বৃত্তের_পরিধি") => {
                let r = self.lower_expr_dec(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(
                    b,
                    "kl_geo_circle_circumference",
                    &[r],
                )))
            }
            ("জ্যামিতি", "উপবৃত্তের_ক্ষেত্রফল") =>
            {
                let rx = self.lower_expr_dec(b, &args[0], env)?;
                let ry = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_geo_ellipse_area", &[rx, ry])))
            }
            ("জ্যামিতি", "উপবৃত্তের_পরিধি") => {
                let rx = self.lower_expr_dec(b, &args[0], env)?;
                let ry = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(
                    b,
                    "kl_geo_ellipse_circumference",
                    &[rx, ry],
                )))
            }
            ("জ্যামিতি", "ত্রিভুজের_ক্ষেত্রফল") =>
            {
                let x1 = self.lower_expr_dec(b, &args[0], env)?;
                let y1 = self.lower_expr_dec(b, &args[1], env)?;
                let x2 = self.lower_expr_dec(b, &args[2], env)?;
                let y2 = self.lower_expr_dec(b, &args[3], env)?;
                let x3 = self.lower_expr_dec(b, &args[4], env)?;
                let y3 = self.lower_expr_dec(b, &args[5], env)?;
                Ok(CVal::Dec(self.call_rt(
                    b,
                    "kl_geo_triangle_area",
                    &[x1, y1, x2, y2, x3, y3],
                )))
            }
            ("জ্যামিতি", "বহুভুজের_ক্ষেত্রফল") => {
                let pts = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_geo_polygon_area", &[pts])))
            }
            ("জ্যামিতি", "গোলকের_আয়তন") => {
                let r = self.lower_expr_dec(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_geo_sphere_volume", &[r])))
            }
            ("জ্যামিতি", "গোলকের_পৃষ্ঠফল") => {
                let r = self.lower_expr_dec(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_geo_sphere_surface", &[r])))
            }
            ("জ্যামিতি", "শঙ্কুর_আয়তন") => {
                let r = self.lower_expr_dec(b, &args[0], env)?;
                let h = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_geo_cone_volume", &[r, h])))
            }
            ("জ্যামিতি", "শঙ্কুর_পৃষ্ঠফল") => {
                let r = self.lower_expr_dec(b, &args[0], env)?;
                let h = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_geo_cone_surface", &[r, h])))
            }
            ("জ্যামিতি", "সিলিন্ডারের_আয়তন") => {
                let r = self.lower_expr_dec(b, &args[0], env)?;
                let h = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(
                    b,
                    "kl_geo_cylinder_volume",
                    &[r, h],
                )))
            }
            ("জ্যামিতি", "সিলিন্ডারের_পৃষ্ঠফল") =>
            {
                let r = self.lower_expr_dec(b, &args[0], env)?;
                let h = self.lower_expr_dec(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(
                    b,
                    "kl_geo_cylinder_surface",
                    &[r, h],
                )))
            }
            ("জ্যামিতি", "নিয়মিত_বহুভুজ") => {
                let cx = self.lower_expr_dec(b, &args[0], env)?;
                let cy = self.lower_expr_dec(b, &args[1], env)?;
                let r = self.lower_expr_dec(b, &args[2], env)?;
                let n = self.lower_expr_num(b, &args[3], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_geo_regular_polygon", &[cx, cy, r, n]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }
            ("জ্যামিতি", "উপবৃত্ত_বিন্দু") => {
                let cx = self.lower_expr_dec(b, &args[0], env)?;
                let cy = self.lower_expr_dec(b, &args[1], env)?;
                let rx = self.lower_expr_dec(b, &args[2], env)?;
                let ry = self.lower_expr_dec(b, &args[3], env)?;
                let n = self.lower_expr_num(b, &args[4], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_geo_ellipse_points", &[cx, cy, rx, ry, n]),
                    Box::new(Ty::Arr(Box::new(Ty::Dec))),
                ))
            }
            ("জ্যামিতি", "রেখার_ছেদ") => {
                let x1 = self.lower_expr_dec(b, &args[0], env)?;
                let y1 = self.lower_expr_dec(b, &args[1], env)?;
                let x2 = self.lower_expr_dec(b, &args[2], env)?;
                let y2 = self.lower_expr_dec(b, &args[3], env)?;
                let x3 = self.lower_expr_dec(b, &args[4], env)?;
                let y3 = self.lower_expr_dec(b, &args[5], env)?;
                let x4 = self.lower_expr_dec(b, &args[6], env)?;
                let y4 = self.lower_expr_dec(b, &args[7], env)?;
                Ok(CVal::Arr(
                    self.call_rt(
                        b,
                        "kl_geo_line_intersect",
                        &[x1, y1, x2, y2, x3, y3, x4, y4],
                    ),
                    Box::new(Ty::Dec),
                ))
            }
            ("জ্যামিতি", "বিন্দু_বহুভুজে_আছে") => {
                let px = self.lower_expr_dec(b, &args[0], env)?;
                let py = self.lower_expr_dec(b, &args[1], env)?;
                let pts = self.lower_expr_arr(b, &args[2], env)?;
                Ok(CVal::Bool(self.call_rt(
                    b,
                    "kl_geo_point_in_polygon",
                    &[px, py, pts],
                )))
            }

            // পরিসংখ্যান
            ("পরিসংখ্যান", "সমষ্টি") => {
                let v = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_stat_sum", &[v])))
            }
            ("পরিসংখ্যান", "গড়") => {
                let v = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_stat_mean", &[v])))
            }
            ("পরিসংখ্যান", "মধ্যক") => {
                let v = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_stat_median", &[v])))
            }
            ("পরিসংখ্যান", "প্রচুরক") => {
                let v = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_stat_mode", &[v])))
            }
            ("পরিসংখ্যান", "ভেদাংক") => {
                let v = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_stat_variance", &[v])))
            }
            ("পরিসংখ্যান", "আদর্শ_বিচ্যুতি") => {
                let v = self.lower_expr_arr(b, &args[0], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_stat_stddev", &[v])))
            }
            ("পরিসংখ্যান", "সহভেদাংক") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let c = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_stat_covariance", &[a, c])))
            }
            ("পরিসংখ্যান", "সহসম্পর্ক") => {
                let a = self.lower_expr_arr(b, &args[0], env)?;
                let c = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Dec(self.call_rt(b, "kl_stat_correlation", &[a, c])))
            }
            ("পরিসংখ্যান", "রৈখিক_রিগ্রেশন") => {
                let x = self.lower_expr_arr(b, &args[0], env)?;
                let y = self.lower_expr_arr(b, &args[1], env)?;
                Ok(CVal::Arr(
                    self.call_rt(b, "kl_stat_linreg", &[x, y]),
                    Box::new(Ty::Dec),
                ))
            }

            ("সিস্টেম", "আর্গুমেন্ট") => Ok(CVal::Arr(
                self.call_rt(b, "kl_sys_args", &[]),
                Box::new(Ty::Txt),
            )),
            ("সিস্টেম", "পরিবেশ") => {
                let name = self.lower_expr_txt(b, &args[0], env)?;
                Ok(CVal::Txt(self.call_rt(b, "kl_sys_env", &[name])))
            }

            ("সময়", "এখন_মিলিসেকেন্ড") => {
                Ok(CVal::Num(self.call_rt(b, "kl_time_now_ms", &[])))
            }
            ("সময়", "সেকেন্ড") => {
                Ok(CVal::Dec(self.call_rt(b, "kl_time_clock", &[])))
            }
            ("সময়", "বছর") => Ok(CVal::Num(self.call_rt(b, "kl_time_year", &[]))),
            ("সময়", "মাস") => Ok(CVal::Num(self.call_rt(b, "kl_time_month", &[]))),
            ("সময়", "দিন") => Ok(CVal::Num(self.call_rt(b, "kl_time_day", &[]))),
            ("সময়", "ঘণ্টা") => {
                Ok(CVal::Num(self.call_rt(b, "kl_time_hour", &[])))
            }
            ("সময়", "মিনিট") => {
                Ok(CVal::Num(self.call_rt(b, "kl_time_minute", &[])))
            }
            ("সময়", "সেকেন্ড_অংশ") => {
                Ok(CVal::Num(self.call_rt(b, "kl_time_second_part", &[])))
            }
            ("সময়", "সপ্তাহের_দিন") => {
                Ok(CVal::Num(self.call_rt(b, "kl_time_weekday", &[])))
            }
            ("সময়", "বর্তমান_তারিখ_লেখা") => {
                Ok(CVal::Txt(self.call_rt(b, "kl_time_now_str", &[])))
            }
            ("সময়", "তারিখ_লেখা") => {
                let ms = self.lower_expr_num(b, &args[0], env)?;
                Ok(CVal::Txt(self.call_rt(b, "kl_time_format_ms", &[ms])))
            }
            ("সময়", "ঘুমাও") => {
                let ms = self.lower_expr_num(b, &args[0], env)?;
                self.call_rt_void(b, "kl_time_sleep_ms", &[ms]);
                Ok(CVal::Void)
            }

            _ => Err(format!(
                "M4 codegen: '{}.{}' এখনো সমর্থিত নয় (গ্রাফিক্স UI ইঞ্জিনের অংশ)",
                module, item
            )),
        }
    }

    fn lower_let(
        &mut self,
        b: &mut FunctionBuilder,
        name: &Ident,
        ty_hint: Option<&TypeExpr>,
        init: &Expr,
        env: &mut Env,
    ) -> Result<(), String> {
        // `ম্যাপ_তৈরি()` carries no type info of its own — unlike array
        // literals (inferred from their elements), an empty map's key/value
        // types can only come from the `ধরি x: ম্যাপ[K, V] = ...` annotation.
        if is_map_new_call(init) {
            let TypeExpr::Map(k, val) = ty_hint.ok_or(
                "M3 codegen: 'ম্যাপ_তৈরি()' ব্যবহারে টাইপ টীকা আবশ্যক, যেমন `ধরি x: ম্যাপ[লেখা, সংখ্যা] = ...`",
            )?
            else {
                return Err("M3 codegen: 'ম্যাপ_তৈরি()'-এর টাইপ টীকা অবশ্যই 'ম্যাপ[K, V]' হতে হবে".into());
            };
            let key_ty = self.resolve_type(k);
            let value_ty = self.resolve_type(val);
            let v = self.lower_map_new(b, &key_ty, &value_ty)?;
            let ty = cval_ty(&v);
            let cty = self.clif_ty_of(&ty);
            let var = b.declare_var(cty);
            b.def_var(var, cval_value(&v));
            env.insert(name.name.clone(), Sym { ty, var });
            return Ok(());
        }
        // An empty `ArrayLiteral` has no element to infer a type from, so —
        // like `ম্যাপ_তৈরি()` above — it only works against a `: Type[]`
        // annotation.
        if matches!(&init.kind, ExprKind::Lit(Lit::Array(elems)) if elems.is_empty()) {
            if let Some(TypeExpr::Array(inner)) = ty_hint {
                let elem_ty = self.resolve_type(inner);
                let v = self.lower_empty_array_lit(b, elem_ty)?;
                let ty = cval_ty(&v);
                let cty = self.clif_ty_of(&ty);
                let var = b.declare_var(cty);
                b.def_var(var, cval_value(&v));
                env.insert(name.name.clone(), Sym { ty, var });
                return Ok(());
            }
        }
        let v = self.lower_expr_for_binding(b, init, env)?;
        let ty = cval_ty(&v);
        if matches!(ty, Ty::Null) {
            return Err("M2 codegen: ফাঁকা মান ভ্যারিয়েবলে বসানো যায় না".into());
        }
        let cty = self.clif_ty_of(&ty);
        let var = b.declare_var(cty);
        b.def_var(var, cval_value(&v));
        env.insert(name.name.clone(), Sym { ty, var });
        Ok(())
    }

    /// Closes every `চেষ্টা` block between the current depth and `target`,
    /// innermost first. Used by the three statements that jump out of one.
    fn unwind_tries(&mut self, b: &mut FunctionBuilder, target: usize) {
        for _ in target..self.try_depth {
            self.call_rt_void(b, "kl_try_exit", &[]);
        }
    }

    /// `a / b` and `a % b` on whole numbers, with the zero divisor split out.
    ///
    /// Returning zero on the failure path is not a result the program can
    /// observe: `kl_fail_div_zero` either ends the process (no `চেষ্টা`
    /// active) or records the failure, and in the latter case the poll that
    /// closes this statement branches to the handler before the value is read.
    fn lower_int_div(&mut self, b: &mut FunctionBuilder, op: BinOp, a: Value, c: Value) -> Value {
        let i64t = ClifType::int(64).unwrap();
        let zero = b.ins().iconst(i64t, 0);
        let is_zero = b.ins().icmp(IntCC::Equal, c, zero);

        let fail_blk = b.create_block();
        let ok_blk = b.create_block();
        let merge_blk = b.create_block();
        b.append_block_param(merge_blk, i64t);
        b.ins().brif(is_zero, fail_blk, &[], ok_blk, &[]);

        b.switch_to_block(fail_blk);
        b.seal_block(fail_blk);
        self.call_rt_void(b, "kl_fail_div_zero", &[]);
        let dummy = b.ins().iconst(i64t, 0);
        b.ins().jump(merge_blk, &[BlockArg::Value(dummy)]);

        b.switch_to_block(ok_blk);
        b.seal_block(ok_blk);
        let r = if matches!(op, BinOp::Mod) {
            b.ins().srem(a, c)
        } else {
            b.ins().sdiv(a, c)
        };
        b.ins().jump(merge_blk, &[BlockArg::Value(r)]);

        b.switch_to_block(merge_blk);
        b.seal_block(merge_blk);
        b.block_params(merge_blk)[0]
    }

    /// Polls for a pending failure if a `চেষ্টা` block is open, branching to
    /// the innermost handler. Emits nothing outside one.
    fn maybe_poll(&mut self, b: &mut FunctionBuilder) {
        if let Some(h) = self.try_handlers.last().copied() {
            self.emit_err_poll(b, h);
        }
    }

    /// Branches to `handler` if the runtime has a failure waiting.
    fn emit_err_poll(&mut self, b: &mut FunctionBuilder, handler: cranelift_codegen::ir::Block) {
        let pending = self.call_rt(b, "kl_err_pending", &[]);
        let cont = b.create_block();
        b.ins().brif(pending, handler, &[], cont, &[]);
        b.switch_to_block(cont);
        b.seal_block(cont);
    }

    /// `চেষ্টা { ... } ধরো(e) { ... }`.
    ///
    /// Kolom has no `throw`: failures are raised by the runtime, which records
    /// them rather than exiting while a block is open (see kolom-runtime's
    /// error section). So this needs no unwinding — the body simply asks after
    /// each statement whether anything went wrong, and the handler collects
    /// the message.
    ///
    /// Known limitation, shared with `রিটার্ন`/`বিরতি`/`চলবে` leaving a scope
    /// early: values bound in the body before the failure are not decref'd on
    /// the way to the handler. That leaks rather than double-frees, which is
    /// the same trade the rest of this backend already makes.
    fn lower_try_catch(
        &mut self,
        b: &mut FunctionBuilder,
        tc: &TryCatchStmt,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        let handler_blk = b.create_block();
        let done_blk = b.create_block();

        self.call_rt_void(b, "kl_try_enter", &[]);
        self.try_depth += 1;
        self.try_handlers.push(handler_blk);

        env.push();
        let mut body_term = false;
        for st in &tc.body.stmts {
            if body_term {
                break;
            }
            body_term = self.lower_stmt(b, st, env, loops)?;
            if !body_term {
                // `FALLIBLE_RT` already polls at each call that can raise, so
                // this boundary poll is a backstop: if that list ever falls
                // behind the runtime, a missed failure surfaces one statement
                // late instead of being swallowed for the rest of the block.
                self.emit_err_poll(b, handler_blk);
            }
        }
        // An empty body still needs one poll, so `handler_blk` has a
        // predecessor and the block stays well-formed.
        if tc.body.stmts.is_empty() {
            self.emit_err_poll(b, handler_blk);
        }
        let body_scope = env.pop_scope();

        self.try_handlers.pop();
        self.try_depth -= 1;
        if !body_term {
            self.decref_scope(b, &body_scope)?;
            self.call_rt_void(b, "kl_try_exit", &[]);
            b.ins().jump(done_blk, &[]);
        }

        // Handler. `kl_err_take` hands over the message as a fresh string the
        // handler owns, so it is decref'd with the rest of the scope.
        b.switch_to_block(handler_blk);
        b.seal_block(handler_blk);
        self.call_rt_void(b, "kl_try_exit", &[]);
        let msg = self.call_rt(b, "kl_err_take", &[]);
        env.push();
        let var = b.declare_var(self.ptr_ty);
        b.def_var(var, msg);
        env.insert(tc.err_var.name.clone(), Sym { ty: Ty::Txt, var });
        let mut handler_term = false;
        for st in &tc.handler.stmts {
            if handler_term {
                break;
            }
            handler_term = self.lower_stmt(b, st, env, loops)?;
        }
        let handler_scope = env.pop_scope();
        if !handler_term {
            self.decref_scope(b, &handler_scope)?;
            b.ins().jump(done_blk, &[]);
        }

        if body_term && handler_term {
            // Nothing reaches `done_blk`. Keep it well-formed and report the
            // statement as terminating, so no further code is emitted into it.
            b.switch_to_block(done_blk);
            b.seal_block(done_blk);
            b.ins()
                .trap(cranelift_codegen::ir::TrapCode::unwrap_user(1));
            return Ok(true);
        }
        b.switch_to_block(done_blk);
        b.seal_block(done_blk);
        Ok(false)
    }

    fn decref_scope(
        &mut self,
        b: &mut FunctionBuilder,
        scope: &HashMap<String, Sym>,
    ) -> Result<(), String> {
        for sym in scope.values() {
            if is_owning(&sym.ty) {
                let v = b.use_var(sym.var);
                self.emit_decref(b, &sym.ty, v)?;
            }
        }
        Ok(())
    }

    fn lower_stmts(
        &mut self,
        b: &mut FunctionBuilder,
        stmts: &[Stmt],
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        env.push();
        let mut term = false;
        for s in stmts {
            if term {
                break;
            }
            term = self.lower_stmt(b, s, env, loops)?;
        }
        let scope = env.pop_scope();
        if !term {
            self.decref_scope(b, &scope)?;
        }
        Ok(term)
    }

    fn lower_stmt(
        &mut self,
        b: &mut FunctionBuilder,
        s: &Stmt,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        match s {
            Stmt::Var(v) => {
                self.lower_let(b, &v.name, v.ty.as_ref(), &v.init, env)?;
                Ok(false)
            }
            Stmt::Const(c) => {
                self.lower_let(b, &c.name, Some(&c.ty), &c.init, env)?;
                Ok(false)
            }
            Stmt::Expr(e) => {
                self.lower_expr(b, e, env)?;
                Ok(false)
            }
            Stmt::Nested(blk) => self.lower_stmts(b, &blk.stmts, env, loops),
            Stmt::If(ifs) => self.lower_if(b, ifs, env, loops),
            Stmt::While(w) => self.lower_while(b, w, env, loops),
            Stmt::Loop(l) => self.lower_count_loop(b, l, env, loops),
            Stmt::ForEach(fe) => self.lower_foreach(b, fe, env, loops),
            Stmt::Return(r) => {
                // The value is produced first: evaluating it may itself fail,
                // and that failure belongs to the `চেষ্টা` block still open
                // around it.
                let ret = match &r.value {
                    Some(e) => match self.lower_expr_for_binding(b, e, env)? {
                        CVal::Void => None,
                        v => Some(cval_value(&v)),
                    },
                    None => None,
                };
                self.unwind_tries(b, 0);
                match ret {
                    Some(val) => b.ins().return_(&[val]),
                    None => b.ins().return_(&[]),
                };
                Ok(true)
            }
            Stmt::Break(_) => {
                let ctx = loops
                    .last()
                    .ok_or("M2 codegen: break লুপের বাইরে ব্যবহার করা যায় না")?;
                let (target, depth) = (ctx.break_block, ctx.try_depth);
                self.unwind_tries(b, depth);
                b.ins().jump(target, &[]);
                Ok(true)
            }
            Stmt::Continue(_) => {
                let ctx = loops
                    .last()
                    .ok_or("M2 codegen: continue লুপের বাইরে ব্যবহার করা যায় না")?;
                let (target, depth) = (ctx.continue_block, ctx.try_depth);
                self.unwind_tries(b, depth);
                b.ins().jump(target, &[]);
                Ok(true)
            }
            Stmt::TryCatch(tc) => self.lower_try_catch(b, tc, env, loops),
            // `ডিসপ্লে { ... }` inside the app body: the widget tree is
            // (re)built by a separate generated `kl_build_ui` function, so
            // here it's a no-op — see `lower_display_body`/`generate_build_ui`.
            Stmt::Display(_) => Ok(false),
            Stmt::Match(m) => self.lower_match_stmt(b, m, env, loops),
            Stmt::Widget(w) => self.lower_widget(b, w, env, loops).map(|_| false),
        }
    }

    /// Lowers one `ডিসপ্লে` widget node into `kl_ui_*` runtime calls.
    /// Container widgets (সারি/কলাম/কার্ড/ডায়ালগ/স্ক্রল) push/pop the
    /// runtime's build stack around their children.
    fn lower_widget(
        &mut self,
        b: &mut FunctionBuilder,
        w: &WidgetNode,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<(), String> {
        let container_kind = match w.kw.as_str() {
            "সারি" => Some("kl_ui_row_kind"),
            "কলাম" => Some("kl_ui_col_kind"),
            "কার্ড" => Some("kl_ui_card_kind"),
            "ডায়ালগ" => Some("kl_ui_dialog_kind"),
            "স্ক্রল" => Some("kl_ui_scroll_kind"),
            _ => None,
        };
        if let Some(kind_fn) = container_kind {
            let kind = self.call_rt(b, kind_fn, &[]);
            self.call_rt_void(b, "kl_ui_push", &[kind]);
            if let Some(body) = &w.body {
                for s in &body.stmts {
                    self.lower_stmt(b, s, env, loops)?;
                }
            }
            self.call_rt_void(b, "kl_ui_pop", &[]);
            return Ok(());
        }

        match w.kw.as_str() {
            "টেক্সট" => {
                let t = self.lower_expr_txt(
                    b,
                    w.args
                        .first()
                        .ok_or("M4 codegen: টেক্সট() একটি আর্গুমেন্ট নেয়")?,
                    env,
                )?;
                self.call_rt_void(b, "kl_ui_text", &[t]);
            }
            "বাটন" => {
                let t = self.lower_expr_txt(
                    b,
                    w.args
                        .first()
                        .ok_or("M4 codegen: বাটন() অন্তত একটি আর্গুমেন্ট নেয়")?,
                    env,
                )?;
                // Optional 2nd arg is a bare function name used as a click
                // handler — Kolom has no first-class functions, so this is
                // resolved statically to that function's address here.
                let handler = match w.args.get(1) {
                    Some(h) => {
                        let ExprKind::Ident(id) = &h.kind else {
                            return Err("M4 codegen: বাটন()-এর হ্যান্ডলার একটি ফাংশনের নাম হতে হবে".into());
                        };
                        let info = self
                            .funcs
                            .get(&id.name)
                            .cloned()
                            .ok_or_else(|| format!("অজানা ফাংশন '{}'", id.name))?;
                        let fref = self.module.declare_func_in_func(info.id, b.func);
                        b.ins().func_addr(self.ptr_ty, fref)
                    }
                    None => b.ins().iconst(self.ptr_ty, 0),
                };
                self.call_rt_void(b, "kl_ui_button", &[t, handler]);
            }
            "ইনপুট" => self.call_rt_void(b, "kl_ui_input", &[]),
            "ক্যানভাস" => {
                let cw = self.lower_expr_num(
                    b,
                    w.args
                        .first()
                        .ok_or("M4 codegen: ক্যানভাস() দুটি আর্গুমেন্ট নেয়")?,
                    env,
                )?;
                let ch = self.lower_expr_num(
                    b,
                    w.args.get(1).ok_or("M4 codegen: ক্যানভাস() দুটি আর্গুমেন্ট নেয়")?,
                    env,
                )?;
                self.call_rt_void(b, "kl_ui_canvas", &[cw, ch]);
            }
            "ছবি" => {
                let p = self.lower_expr_txt(
                    b,
                    w.args.first().ok_or("M4 codegen: ছবি() একটি আর্গুমেন্ট নেয়")?,
                    env,
                )?;
                self.call_rt_void(b, "kl_ui_image", &[p]);
            }
            other => return Err(format!("M4 codegen: '{}' উইজেট এখনো সমর্থিত নয়", other)),
        }
        Ok(())
    }

    fn lower_if(
        &mut self,
        b: &mut FunctionBuilder,
        ifs: &IfStmt,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        let cond = self.lower_expr_bool(b, &ifs.cond, env)?;
        let then_blk = b.create_block();
        let merge_blk = b.create_block();
        let else_blk = if ifs.els.is_some() {
            b.create_block()
        } else {
            merge_blk
        };
        b.ins().brif(cond, then_blk, &[], else_blk, &[]);

        b.switch_to_block(then_blk);
        b.seal_block(then_blk);
        let then_term = self.lower_stmts(b, &ifs.then.stmts, env, loops)?;
        if !then_term {
            b.ins().jump(merge_blk, &[]);
        }

        if let Some(els) = &ifs.els {
            b.switch_to_block(else_blk);
            b.seal_block(else_blk);
            let else_term = match els {
                ElseBranch::Block(blk) => self.lower_stmts(b, &blk.stmts, env, loops)?,
                ElseBranch::If(inner) => self.lower_if(b, inner, env, loops)?,
            };
            if !else_term {
                b.ins().jump(merge_blk, &[]);
            }
        }

        b.switch_to_block(merge_blk);
        b.seal_block(merge_blk);
        Ok(false)
    }

    fn lower_while(
        &mut self,
        b: &mut FunctionBuilder,
        w: &WhileStmt,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        let header = b.create_block();
        let body_blk = b.create_block();
        let merge = b.create_block();
        b.ins().jump(header, &[]);

        b.switch_to_block(header);
        let cond = self.lower_expr_bool(b, &w.cond, env)?;
        b.ins().brif(cond, body_blk, &[], merge, &[]);

        b.switch_to_block(body_blk);
        b.seal_block(body_blk);
        loops.push(LoopCtx {
            continue_block: header,
            break_block: merge,
            try_depth: self.try_depth,
        });
        let term = self.lower_stmts(b, &w.body.stmts, env, loops)?;
        loops.pop();
        if !term {
            b.ins().jump(header, &[]);
        }
        b.seal_block(header);

        b.switch_to_block(merge);
        b.seal_block(merge);
        Ok(false)
    }

    fn lower_count_loop(
        &mut self,
        b: &mut FunctionBuilder,
        l: &LoopStmt,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        let count_val = self.lower_expr_num(b, &l.count, env)?;
        let counter = b.declare_var(types::I64);
        let zero = b.ins().iconst(types::I64, 0);
        b.def_var(counter, zero);

        let header = b.create_block();
        let body_blk = b.create_block();
        let incr_blk = b.create_block();
        let merge = b.create_block();
        b.ins().jump(header, &[]);

        b.switch_to_block(header);
        let cur = b.use_var(counter);
        let cond = b.ins().icmp(IntCC::SignedLessThan, cur, count_val);
        b.ins().brif(cond, body_blk, &[], merge, &[]);

        b.switch_to_block(body_blk);
        b.seal_block(body_blk);
        loops.push(LoopCtx {
            continue_block: incr_blk,
            break_block: merge,
            try_depth: self.try_depth,
        });
        let term = self.lower_stmts(b, &l.body.stmts, env, loops)?;
        loops.pop();
        if !term {
            b.ins().jump(incr_blk, &[]);
        }

        b.switch_to_block(incr_blk);
        b.seal_block(incr_blk);
        let cur2 = b.use_var(counter);
        let one = b.ins().iconst(types::I64, 1);
        let next = b.ins().iadd(cur2, one);
        b.def_var(counter, next);
        b.ins().jump(header, &[]);
        b.seal_block(header);

        b.switch_to_block(merge);
        b.seal_block(merge);
        Ok(false)
    }

    fn lower_foreach(
        &mut self,
        b: &mut FunctionBuilder,
        fe: &ForEachStmt,
        env: &mut Env,
        loops: &mut Vec<LoopCtx>,
    ) -> Result<bool, String> {
        let iter_val = self.lower_expr(b, &fe.iter, env)?;
        let (arr_ptr, elem_ty) = match iter_val {
            CVal::Arr(p, t) => (p, *t),
            _ => return Err("M2 codegen: 'প্রতি' শুধু array-এর উপর কাজ করে".into()),
        };
        let lenf = self.module.declare_func_in_func(self.arr_len, b.func);
        let lencall = b.ins().call(lenf, &[arr_ptr]);
        let len_val = b.inst_results(lencall)[0];

        let idx_var = b.declare_var(types::I64);
        let zero = b.ins().iconst(types::I64, 0);
        b.def_var(idx_var, zero);

        let header = b.create_block();
        let body_blk = b.create_block();
        let incr_blk = b.create_block();
        let merge = b.create_block();
        b.ins().jump(header, &[]);

        b.switch_to_block(header);
        let cur = b.use_var(idx_var);
        let cond = b.ins().icmp(IntCC::SignedLessThan, cur, len_val);
        b.ins().brif(cond, body_blk, &[], merge, &[]);

        b.switch_to_block(body_blk);
        b.seal_block(body_blk);
        env.push();
        let getf = self.module.declare_func_in_func(self.arr_get_ptr, b.func);
        let idx_read = b.use_var(idx_var);
        let getcall = b.ins().call(getf, &[arr_ptr, idx_read]);
        let elem_addr = b.inst_results(getcall)[0];
        let elem_cval = self.load_cval(b, &elem_ty, elem_addr, 0);
        if is_owning(&elem_ty) {
            // Elements are owned by the array; the loop variable borrows a
            // reference for the duration of its own scope, symmetric with
            // the decref below.
            self.emit_incref(b, cval_value(&elem_cval));
        }
        let loop_cty = self.clif_ty_of(&elem_ty);
        let loop_var = b.declare_var(loop_cty);
        b.def_var(loop_var, cval_value(&elem_cval));
        // Handle pattern in for-each (support simple ident only for now)
        let var_name = match &fe.var {
            Pattern::Variant { name, binds, .. } if binds.is_empty() => name.name.clone(),
            _ => "item".to_string(), // fallback for tuple/wildcard
        };
        env.insert(
            var_name,
            Sym {
                ty: elem_ty,
                var: loop_var,
            },
        );

        loops.push(LoopCtx {
            continue_block: incr_blk,
            break_block: merge,
            try_depth: self.try_depth,
        });
        let term = self.lower_stmts(b, &fe.body.stmts, env, loops)?;
        loops.pop();
        let loopvar_scope = env.pop_scope();
        if !term {
            self.decref_scope(b, &loopvar_scope)?;
            b.ins().jump(incr_blk, &[]);
        }

        b.switch_to_block(incr_blk);
        b.seal_block(incr_blk);
        let cur2 = b.use_var(idx_var);
        let one = b.ins().iconst(types::I64, 1);
        let next = b.ins().iadd(cur2, one);
        b.def_var(idx_var, next);
        b.ins().jump(header, &[]);
        b.seal_block(header);

        b.switch_to_block(merge);
        b.seal_block(merge);
        Ok(false)
    }

    fn zero_return(&mut self, b: &mut FunctionBuilder, ret: &Ty) -> Result<(), String> {
        match ret {
            Ty::Null => {
                b.ins().return_(&[]);
            }
            Ty::Num => {
                let z = b.ins().iconst(types::I64, 0);
                b.ins().return_(&[z]);
            }
            Ty::Dec => {
                let z = b.ins().f64const(0.0);
                b.ins().return_(&[z]);
            }
            Ty::Bool => {
                let z = b.ins().iconst(types::I8, 0);
                b.ins().return_(&[z]);
            }
            Ty::Ch => {
                let z = b.ins().iconst(types::I64, 0);
                b.ins().return_(&[z]);
            }
            Ty::Txt | Ty::Arr(_) | Ty::Tuple(_) | Ty::Shared(_) | Ty::Struct(_, _) => {
                let z = b.ins().iconst(self.ptr_ty, 0);
                b.ins().return_(&[z]);
            }
            Ty::Enum(_, _) => {
                let z = b.ins().iconst(self.ptr_ty, 0);
                b.ins().return_(&[z]);
            }
            other => return Err(format!("M2 codegen: রিটার্ন টাইপ '{}' এখনো সমর্থিত নয়", other)),
        }
        Ok(())
    }

    fn lower_func(&mut self, name: &str, params: &[Param], body: &Block) -> Result<(), String> {
        let info = self
            .funcs
            .get(name)
            .cloned()
            .expect("function was pre-declared");
        let mut sig = self.make_signature(&info.params, &info.ret)?;
        sig.params.push(AbiParam::new(self.ptr_ty));
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fbx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbx);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            b.seal_block(entry);
            let block_params: Vec<Value> = b.block_params(entry).to_vec();

            let mut env = Env::new();
            env.push();
            let mut pidx = 0usize;
            for (p, pty) in params.iter().zip(info.params.iter()) {
                let sym = self.bind_param(&mut b, pty, &block_params, &mut pidx);
                env.insert(p.name.name.clone(), sym);
            }
            if !info.free_vars.is_empty() {
                let closure_env = block_params[pidx];
                for (index, name) in info.free_vars.iter().enumerate() {
                    // Get type from the environment if the variable is already bound
                    let ty = env.lookup(name).map(|s| s.ty.clone()).unwrap_or(Ty::Unknown);
                    let clif_ty = self.clif_ty_of(&ty);
                    let var = b.declare_var(clif_ty);
                    let index_value = b.ins().iconst(types::I64, index as i64);
                    let value = match &ty {
                        Ty::Dec => self.call_rt(
                            &mut b,
                            "kl_closure_env_get_f64",
                            &[closure_env, index_value],
                        ),
                        Ty::Num | Ty::Bool | Ty::Ch => self.call_rt(
                            &mut b,
                            "kl_closure_env_get_i64",
                            &[closure_env, index_value],
                        ),
                        Ty::Txt
                        | Ty::Arr(_)
                        | Ty::Tuple(_)
                        | Ty::Shared(_)
                        | Ty::Struct(_, _)
                        | Ty::Enum(_, _)
                        | Ty::Map(_, _)
                        | Ty::Func(_, _) => self.call_rt(
                            &mut b,
                            "kl_closure_env_get_ptr",
                            &[closure_env, index_value],
                        ),
                        Ty::Null | Ty::Unknown | Ty::Err => b.ins().iconst(self.ptr_ty, 0),
                    };
                    b.def_var(var, value);
                    env.insert(
                        name.clone(),
                        Sym {
                            ty: ty.clone(),
                            var,
                        },
                    );
                }
            }

            let mut loops: Vec<LoopCtx> = Vec::new();
            let term = self.lower_stmts(&mut b, &body.stmts, &mut env, &mut loops)?;
            env.pop_scope();
            if !term {
                self.zero_return(&mut b, &info.ret)?;
            }
            let cfg = self.module.target_config();
            b.finalize(cfg);
        }
        self.module
            .define_function(info.id, &mut ctx)
            .map_err(|e| format!("{}:\n{}", e, ctx.func.display()))?;
        self.module.clear_context(&mut ctx);
        Ok(())
    }

    /// Emits `kl_build_ui()`, which clears and re-populates the runtime's
    /// widget tree from the app's `ডিসপ্লে` block. Registered with the
    /// runtime as the rebuild hook, so state changes from a button/tick
    /// handler re-run this and repaint (`engine.md`'s rebuild cycle).
    fn generate_build_ui(&mut self, build_id: FuncId, display: &Block) -> Result<(), String> {
        let sig = self.module.make_signature();
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fbx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbx);
            let entry = b.create_block();
            b.switch_to_block(entry);
            b.seal_block(entry);
            let mut env = Env::new();
            env.push();
            let mut loops: Vec<LoopCtx> = Vec::new();
            self.call_rt_void(&mut b, "kl_ui_begin", &[]);
            for s in &display.stmts {
                self.lower_stmt(&mut b, s, &mut env, &mut loops)?;
            }
            env.pop_scope();
            b.ins().return_(&[]);
            let cfg = self.module.target_config();
            b.finalize(cfg);
        }
        self.module
            .define_function(build_id, &mut ctx)
            .map_err(|e| e.to_string())?;
        self.module.clear_context(&mut ctx);
        Ok(())
    }

    fn lower_main(
        &mut self,
        main_id: FuncId,
        app: &AppDecl,
        build_ui: Option<FuncId>,
    ) -> Result<(), String> {
        let mut sig = self.module.make_signature();
        sig.returns.push(AbiParam::new(types::I32));
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fbx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbx);
            let entry = b.create_block();
            b.switch_to_block(entry);
            b.seal_block(entry);
            let mut env = Env::new();
            env.push();
            let mut loops: Vec<LoopCtx> = Vec::new();

            // Every `শেয়ার T` constant's cell is allocated exactly once,
            // here, before anything else runs — including `kl_ui_init`,
            // since a UI handler may read one on the very first rebuild.
            for name in self.shared_const_order.clone() {
                let (data_id, _inner_ty, init) = self.shared_consts.get(&name).cloned().unwrap();
                let v = self.lower_expr(&mut b, &init, &mut env)?;
                let gv = self.module.declare_data_in_func(data_id, b.func);
                let addr = b.ins().symbol_value(self.ptr_ty, gv);
                self.store_cval(&mut b, &v, addr, 0);
            }

            // A UI app opens its window BEFORE running the app body, because
            // body statements like `গ্রাফিক্স.টিক(...)` install timers on
            // that window.
            if build_ui.is_some() {
                let title = app
                    .name
                    .as_ref()
                    .map(|n| n.name.clone())
                    .unwrap_or_else(|| "কলম".to_string());
                let title_val = self.make_str(&mut b, title.as_bytes())?;
                let tv = cval_value(&title_val);
                self.call_rt_void(&mut b, "kl_ui_init", &[tv]);
            }

            let term = self.lower_stmts(&mut b, &app.body.stmts, &mut env, &mut loops)?;
            env.pop_scope();

            if !term {
                if let Some(build_id) = build_ui {
                    let fref = self.module.declare_func_in_func(build_id, b.func);
                    let addr = b.ins().func_addr(self.ptr_ty, fref);
                    self.call_rt_void(&mut b, "kl_ui_set_rebuild", &[addr]);
                    b.ins().call(fref, &[]);
                    self.call_rt_void(&mut b, "kl_ui_show_and_run", &[]);
                }
                let zero = b.ins().iconst(types::I32, 0);
                b.ins().return_(&[zero]);
            }
            let cfg = self.module.target_config();
            b.finalize(cfg);
        }
        self.module
            .define_function(main_id, &mut ctx)
            .map_err(|e| format!("{}:\n{}", e, ctx.func.display()))?;
        self.module.clear_context(&mut ctx);
        Ok(())
    }

    fn generate_struct_drop(&mut self, name: &str) -> Result<(), String> {
        let layout = self
            .structs
            .get(name)
            .cloned()
            .expect("struct pre-declared");
        let mut sig = self.module.make_signature();
        sig.params.push(AbiParam::new(self.ptr_ty));
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fbx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbx);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            b.seal_block(entry);
            let self_ptr = b.block_params(entry)[0];
            for (idx, (_fname, fty)) in layout.fields.iter().enumerate() {
                if is_owning(fty) {
                    let offset = (8 + idx * 8) as i32;
                    let cty = self.clif_ty_of(fty);
                    let fval = b.ins().load(cty, MemFlagsData::trusted(), self_ptr, offset);
                    self.emit_decref(&mut b, fty, fval)?;
                }
            }
            b.ins().return_(&[]);
            let cfg = self.module.target_config();
            b.finalize(cfg);
        }
        self.module
            .define_function(layout.drop_id, &mut ctx)
            .map_err(|e| e.to_string())?;
        self.module.clear_context(&mut ctx);
        Ok(())
    }

    /// Generates `full_decref_id`: `kl_struct_decref(self, field_count,
    /// &drop_id)`, wrapped as a standalone `fn(*mut u8)` so its address can
    /// be handed to `kl_arr_new`/`kl_shared_new` as a drop callback — see
    /// `StructLayout::full_decref_id`.
    fn generate_struct_full_decref(&mut self, name: &str) -> Result<(), String> {
        let layout = self
            .structs
            .get(name)
            .cloned()
            .expect("struct pre-declared");
        let mut sig = self.module.make_signature();
        sig.params.push(AbiParam::new(self.ptr_ty));
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fbx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbx);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            b.seal_block(entry);
            let self_ptr = b.block_params(entry)[0];
            let drop_fref = self.module.declare_func_in_func(layout.drop_id, b.func);
            let drop_addr = b.ins().func_addr(self.ptr_ty, drop_fref);
            let fc_const = b.ins().iconst(types::I64, layout.fields.len() as i64);
            let f = self.module.declare_func_in_func(self.struct_decref, b.func);
            b.ins().call(f, &[self_ptr, fc_const, drop_addr]);
            b.ins().return_(&[]);
            let cfg = self.module.target_config();
            b.finalize(cfg);
        }
        self.module
            .define_function(layout.full_decref_id, &mut ctx)
            .map_err(|e| e.to_string())?;
        self.module.clear_context(&mut ctx);
        Ok(())
    }

    fn generate_enum_drop(&mut self, name: &str) -> Result<(), String> {
        let layout = self.enums.get(name).cloned().expect("enum pre-declared");
        let mut sig = self.module.make_signature();
        sig.params.push(AbiParam::new(self.ptr_ty));
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fbx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbx);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            b.seal_block(entry);
            let self_ptr = b.block_params(entry)[0];
            let tag = b
                .ins()
                .load(types::I64, MemFlagsData::trusted(), self_ptr, 8);
            let done = b.create_block();

            for variant in layout
                .variants
                .iter()
                .filter(|variant| variant.payload.iter().any(is_owning))
            {
                let arm = b.create_block();
                let next = b.create_block();
                let expected = b.ins().iconst(types::I64, variant.tag);
                let matches = b.ins().icmp(IntCC::Equal, tag, expected);
                b.ins().brif(matches, arm, &[], next, &[]);

                b.switch_to_block(arm);
                b.seal_block(arm);
                for (index, ty) in variant.payload.iter().enumerate() {
                    if is_owning(ty) {
                        let value = b.ins().load(
                            self.clif_ty_of(ty),
                            MemFlagsData::trusted(),
                            self_ptr,
                            (16 + index * 8) as i32,
                        );
                        self.emit_decref(&mut b, ty, value)?;
                    }
                }
                b.ins().jump(done, &[]);

                b.switch_to_block(next);
                b.seal_block(next);
            }
            b.ins().jump(done, &[]);
            b.switch_to_block(done);
            b.seal_block(done);
            b.ins().return_(&[]);
            let cfg = self.module.target_config();
            b.finalize(cfg);
        }
        self.module
            .define_function(layout.drop_id, &mut ctx)
            .map_err(|e| e.to_string())?;
        self.module.clear_context(&mut ctx);
        Ok(())
    }

    fn generate_enum_full_decref(&mut self, name: &str) -> Result<(), String> {
        let layout = self.enums.get(name).cloned().expect("enum pre-declared");
        let mut sig = self.module.make_signature();
        sig.params.push(AbiParam::new(self.ptr_ty));
        let mut ctx = self.module.make_context();
        ctx.func.signature = sig;
        let mut fbx = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbx);
            let entry = b.create_block();
            b.append_block_params_for_function_params(entry);
            b.switch_to_block(entry);
            b.seal_block(entry);
            let self_ptr = b.block_params(entry)[0];
            let drop_fref = self.module.declare_func_in_func(layout.drop_id, b.func);
            let drop_addr = b.ins().func_addr(self.ptr_ty, drop_fref);
            let field_count = b.ins().iconst(types::I64, (layout.max_payload + 1) as i64);
            let f = self.module.declare_func_in_func(self.struct_decref, b.func);
            b.ins().call(f, &[self_ptr, field_count, drop_addr]);
            b.ins().return_(&[]);
            let cfg = self.module.target_config();
            b.finalize(cfg);
        }
        self.module
            .define_function(layout.full_decref_id, &mut ctx)
            .map_err(|e| e.to_string())?;
        self.module.clear_context(&mut ctx);
        Ok(())
    }
}

fn num_binop(b: &mut FunctionBuilder, op: BinOp, a: Value, c: Value) -> Result<CVal, String> {
    Ok(match op {
        BinOp::Add => CVal::Num(b.ins().iadd(a, c)),
        BinOp::Sub => CVal::Num(b.ins().isub(a, c)),
        BinOp::Mul => CVal::Num(b.ins().imul(a, c)),
        BinOp::Div => CVal::Num(b.ins().sdiv(a, c)),
        BinOp::Mod => CVal::Num(b.ins().srem(a, c)),
        BinOp::Eq => CVal::Bool(b.ins().icmp(IntCC::Equal, a, c)),
        BinOp::Neq => CVal::Bool(b.ins().icmp(IntCC::NotEqual, a, c)),
        BinOp::Lt => CVal::Bool(b.ins().icmp(IntCC::SignedLessThan, a, c)),
        BinOp::Gt => CVal::Bool(b.ins().icmp(IntCC::SignedGreaterThan, a, c)),
        BinOp::Le => CVal::Bool(b.ins().icmp(IntCC::SignedLessThanOrEqual, a, c)),
        BinOp::Ge => CVal::Bool(b.ins().icmp(IntCC::SignedGreaterThanOrEqual, a, c)),
        BinOp::And | BinOp::Or => return Err("M2 codegen: and/or শুধু 'বুলিয়ান'-এ প্রযোজ্য".into()),
    })
}

fn dec_binop(b: &mut FunctionBuilder, op: BinOp, a: Value, c: Value) -> Result<CVal, String> {
    Ok(match op {
        BinOp::Add => CVal::Dec(b.ins().fadd(a, c)),
        BinOp::Sub => CVal::Dec(b.ins().fsub(a, c)),
        BinOp::Mul => CVal::Dec(b.ins().fmul(a, c)),
        BinOp::Div => CVal::Dec(b.ins().fdiv(a, c)),
        BinOp::Eq => CVal::Bool(b.ins().fcmp(FloatCC::Equal, a, c)),
        BinOp::Neq => CVal::Bool(b.ins().fcmp(FloatCC::NotEqual, a, c)),
        BinOp::Lt => CVal::Bool(b.ins().fcmp(FloatCC::LessThan, a, c)),
        BinOp::Gt => CVal::Bool(b.ins().fcmp(FloatCC::GreaterThan, a, c)),
        BinOp::Le => CVal::Bool(b.ins().fcmp(FloatCC::LessThanOrEqual, a, c)),
        BinOp::Ge => CVal::Bool(b.ins().fcmp(FloatCC::GreaterThanOrEqual, a, c)),
        BinOp::Mod => return Err("M2 codegen: দশমিকের mod এখনো সমর্থিত নয়".into()),
        BinOp::And | BinOp::Or => return Err("M2 codegen: and/or শুধু 'বুলিয়ান'-এ প্রযোজ্য".into()),
    })
}

fn bool_binop(b: &mut FunctionBuilder, op: BinOp, a: Value, c: Value) -> Result<CVal, String> {
    Ok(match op {
        BinOp::Eq => CVal::Bool(b.ins().icmp(IntCC::Equal, a, c)),
        BinOp::Neq => CVal::Bool(b.ins().icmp(IntCC::NotEqual, a, c)),
        // Short-circuit evaluation is implemented in `lower_expr` for
        // `&&`/`এবং` and `||`/`অথবা`; this fallback only handles direct values.
        BinOp::And => CVal::Bool(b.ins().band(a, c)),
        BinOp::Or => CVal::Bool(b.ins().bor(a, c)),
        _ => return Err("M2 codegen: এই অপারেটর 'বুলিয়ান'-এ প্রযোজ্য নয়".into()),
    })
}

fn declare_import(
    module: &mut ObjectModule,
    name: &str,
    params: &[ClifType],
    rets: &[ClifType],
) -> Result<FuncId, String> {
    let mut sig = module.make_signature();
    for p in params {
        sig.params.push(AbiParam::new(*p));
    }
    for r in rets {
        sig.returns.push(AbiParam::new(*r));
    }
    module
        .declare_function(name, Linkage::Import, &sig)
        .map_err(|e| e.to_string())
}

/// Compiles `prog` to a native object file's bytes. Runs kolom-sema's
/// validator first (mirroring what kolom-cli's `check_program` does before
/// invoking the existing C backend) so this can be called standalone.
pub fn emit(prog: &Program) -> Result<Vec<u8>, String> {
    emit_for(prog, crate::link::Target::host())
}

/// As `emit`, but generating code for an explicit target.
pub fn emit_for(prog: &Program, target: crate::link::Target) -> Result<Vec<u8>, String> {
    let (diags, sema_types) = kolom_sema::analyze_typed(prog);
    if !diags.is_empty() {
        let msgs: Vec<String> = diags
            .iter()
            .map(|d| format!("{}:{}: {}", d.line, d.col, d.message))
            .collect();
        return Err(format!("সিমান্টিক ত্রুটি:\n{}", msgs.join("\n")));
    }
    // Generic enums with type parameters: proceed with codegen (type-erased fallback)
    // Non-generic enums continue to work as before
    // Full generic enum codegen can be added in future enhancements
    _ = prog.enums.iter().find(|decl| !decl.type_params.is_empty()); // track for future

    let mut flag_builder = settings::builder();
    flag_builder
        .set("is_pic", "false")
        .map_err(|e| e.to_string())?;
    // Cranelift defaults to `none`, which disables essentially all
    // optimization — measured ~2x slower on compute-bound Kolom code.
    // `কলম বিল্ড` produces release artifacts, so optimize by default.
    flag_builder
        .set("opt_level", "speed")
        .map_err(|e| e.to_string())?;
    let isa_builder = crate::link::isa_builder(target)?;
    let isa = isa_builder
        .finish(settings::Flags::new(flag_builder))
        .map_err(|e| e.to_string())?;
    let obj_builder = ObjectBuilder::new(
        isa,
        "kolom_module",
        cranelift_module::default_libcall_names(),
    )
    .map_err(|e| e.to_string())?;
    let mut module = ObjectModule::new(obj_builder);
    let ptr_ty = module.target_config().pointer_type();
    let i64t = types::I64;

    let print_num = declare_import(&mut module, "kl_print_num", &[i64t], &[])?;
    let print_bool = declare_import(&mut module, "kl_print_bool", &[types::I8], &[])?;
    let print_text = declare_import(&mut module, "kl_print_text", &[ptr_ty], &[])?;
    let num_to_text = declare_import(&mut module, "kl_num_to_text", &[i64t], &[ptr_ty])?;
    let rc_incref = declare_import(&mut module, "kl_rc_incref", &[ptr_ty], &[])?;
    let str_new = declare_import(&mut module, "kl_str_new", &[ptr_ty, i64t], &[ptr_ty])?;
    let _str_len = declare_import(&mut module, "kl_str_len", &[ptr_ty], &[i64t])?;
    let str_copy = declare_import(&mut module, "kl_str_copy", &[ptr_ty], &[ptr_ty])?;
    let str_decref = declare_import(&mut module, "kl_str_decref", &[ptr_ty], &[])?;
    let arr_new = declare_import(&mut module, "kl_arr_new", &[i64t, i64t, ptr_ty], &[ptr_ty])?;
    let arr_len = declare_import(&mut module, "kl_arr_len", &[ptr_ty], &[i64t])?;
    let arr_get_ptr = declare_import(&mut module, "kl_arr_get_ptr", &[ptr_ty, i64t], &[ptr_ty])?;
    let arr_push = declare_import(&mut module, "kl_arr_push", &[ptr_ty, ptr_ty], &[])?;
    let arr_push_grow = declare_import(
        &mut module,
        "kl_arr_push_grow",
        &[ptr_ty, ptr_ty],
        &[ptr_ty],
    )?;
    let arr_concat = declare_import(&mut module, "kl_arr_concat", &[ptr_ty, ptr_ty], &[ptr_ty])?;
    let arr_decref = declare_import(&mut module, "kl_arr_decref", &[ptr_ty], &[])?;
    let shared_new = declare_import(&mut module, "kl_shared_new", &[i64t, ptr_ty], &[ptr_ty])?;
    let shared_payload_ptr =
        declare_import(&mut module, "kl_shared_payload_ptr", &[ptr_ty], &[ptr_ty])?;
    let shared_decref = declare_import(&mut module, "kl_shared_decref", &[ptr_ty], &[])?;
    let struct_new = declare_import(&mut module, "kl_struct_new", &[i64t], &[ptr_ty])?;
    let struct_decref = declare_import(
        &mut module,
        "kl_struct_decref",
        &[ptr_ty, i64t, ptr_ty],
        &[],
    )?;

    let f64t = types::F64;
    let i8t = types::I8;
    #[rustfmt::skip]
    let stdlib_imports: &[(&str, &[ClifType], &[ClifType])] = &[
        // Closure environments
        ("kl_closure_env_new", &[i64t], &[ptr_ty]),
        ("kl_closure_env_set_i64", &[ptr_ty, i64t, i64t], &[]),
        ("kl_closure_env_set_f64", &[ptr_ty, i64t, f64t], &[]),
        ("kl_closure_env_set_ptr", &[ptr_ty, i64t, ptr_ty, i64t], &[]),
        ("kl_closure_env_get_i64", &[ptr_ty, i64t], &[i64t]),
        ("kl_closure_env_get_f64", &[ptr_ty, i64t], &[f64t]),
        ("kl_closure_env_get_ptr", &[ptr_ty, i64t], &[ptr_ty]),
        ("kl_closure_new", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_closure_get_func", &[ptr_ty], &[ptr_ty]),
        ("kl_closure_get_env", &[ptr_ty], &[ptr_ty]),
        ("kl_closure_env_free", &[ptr_ty], &[]),
        ("kl_closure_decref", &[ptr_ty], &[]),
        // গণিত
        ("kl_math_abs", &[i64t], &[i64t]),
        ("kl_math_fabs", &[f64t], &[f64t]),
        ("kl_math_sqrt", &[f64t], &[f64t]),
        ("kl_math_cbrt", &[f64t], &[f64t]),
        ("kl_math_pow", &[f64t, f64t], &[f64t]),
        ("kl_math_exp", &[f64t], &[f64t]),
        ("kl_math_floor", &[f64t], &[i64t]),
        ("kl_math_ceil", &[f64t], &[i64t]),
        ("kl_math_round", &[f64t], &[i64t]),
        ("kl_math_trunc", &[f64t], &[i64t]),
        ("kl_math_round_to", &[f64t, i64t], &[f64t]),
        ("kl_math_sin", &[f64t], &[f64t]),
        ("kl_math_cos", &[f64t], &[f64t]),
        ("kl_math_tan", &[f64t], &[f64t]),
        ("kl_math_sinh", &[f64t], &[f64t]),
        ("kl_math_cosh", &[f64t], &[f64t]),
        ("kl_math_tanh", &[f64t], &[f64t]),
        ("kl_math_asin", &[f64t], &[f64t]),
        ("kl_math_acos", &[f64t], &[f64t]),
        ("kl_math_atan", &[f64t], &[f64t]),
        ("kl_math_atan2", &[f64t, f64t], &[f64t]),
        ("kl_math_hypot", &[f64t, f64t], &[f64t]),
        ("kl_math_ln", &[f64t], &[f64t]),
        ("kl_math_log10", &[f64t], &[f64t]),
        ("kl_math_log_base", &[f64t, f64t], &[f64t]),
        ("kl_math_gcd", &[i64t, i64t], &[i64t]),
        ("kl_math_lcm", &[i64t, i64t], &[i64t]),
        ("kl_math_factorial", &[i64t], &[i64t]),
        ("kl_math_ncr", &[i64t, i64t], &[i64t]),
        ("kl_math_npr", &[i64t, i64t], &[i64t]),
        ("kl_math_sign_i", &[i64t], &[i64t]),
        ("kl_math_sign_f", &[f64t], &[f64t]),
        ("kl_math_min_i", &[i64t, i64t], &[i64t]),
        ("kl_math_max_i", &[i64t, i64t], &[i64t]),
        ("kl_math_min_f", &[f64t, f64t], &[f64t]),
        ("kl_math_max_f", &[f64t, f64t], &[f64t]),
        ("kl_math_fmod", &[f64t, f64t], &[f64t]),
        ("kl_dec_to_text", &[f64t], &[ptr_ty]),
        ("kl_bool_to_text", &[i8t], &[ptr_ty]),
        ("kl_parse_num", &[ptr_ty], &[i64t]),
        ("kl_parse_dec", &[ptr_ty], &[f64t]),
        // লেখা
        ("kl_str_char_at", &[ptr_ty, i64t], &[i64t]),
        ("kl_char_from_num", &[i64t], &[i64t]),
        ("kl_char_to_text", &[i64t], &[ptr_ty]),
        ("kl_str_concat", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_str_cplen", &[ptr_ty], &[i64t]),
        ("kl_str_upper", &[ptr_ty], &[ptr_ty]),
        ("kl_str_lower", &[ptr_ty], &[ptr_ty]),
        ("kl_str_trim", &[ptr_ty], &[ptr_ty]),
        ("kl_str_split", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_str_join", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_str_replace", &[ptr_ty, ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_str_find", &[ptr_ty, ptr_ty], &[i64t]),
        ("kl_str_slice", &[ptr_ty, i64t, i64t], &[ptr_ty]),
        ("kl_str_starts_with", &[ptr_ty, ptr_ty], &[i8t]),
        ("kl_str_ends_with", &[ptr_ty, ptr_ty], &[i8t]),
        ("kl_str_contains", &[ptr_ty, ptr_ty], &[i8t]),
        ("kl_str_repeat", &[ptr_ty, i64t], &[ptr_ty]),
        ("kl_str_reverse", &[ptr_ty], &[ptr_ty]),
        // ফাইল / ফাইলসিস্টেম
        ("kl_io_write_file", &[ptr_ty, ptr_ty], &[]),
        ("kl_io_append_file", &[ptr_ty, ptr_ty], &[]),
        ("kl_io_read_file", &[ptr_ty], &[ptr_ty]),
        ("kl_io_read_line", &[], &[ptr_ty]),
        ("kl_io_read_lines", &[ptr_ty], &[ptr_ty]),
        ("kl_fs_exists", &[ptr_ty], &[i8t]),
        ("kl_fs_dir_exists", &[ptr_ty], &[i8t]),
        ("kl_fs_mkdir", &[ptr_ty], &[]),
        ("kl_fs_remove", &[ptr_ty], &[]),
        ("kl_fs_rmdir_all", &[ptr_ty], &[]),
        ("kl_fs_copy", &[ptr_ty, ptr_ty], &[]),
        ("kl_fs_copy_dir_all", &[ptr_ty, ptr_ty], &[]),
        ("kl_fs_rename", &[ptr_ty, ptr_ty], &[]),
        ("kl_fs_list", &[ptr_ty], &[ptr_ty]),
        ("kl_fs_size", &[ptr_ty], &[i64t]),
        ("kl_fs_mtime_ms", &[ptr_ty], &[i64t]),
        ("kl_fs_cwd", &[], &[ptr_ty]),
        // পাথ
        ("kl_path_join", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_path_basename", &[ptr_ty], &[ptr_ty]),
        ("kl_path_dirname", &[ptr_ty], &[ptr_ty]),
        ("kl_path_extension", &[ptr_ty], &[ptr_ty]),
        ("kl_path_abs", &[ptr_ty], &[ptr_ty]),
        // র‍্যান্ডম
        ("kl_rand_seed", &[i64t], &[]),
        ("kl_rand_num", &[], &[i64t]),
        ("kl_rand_between", &[i64t, i64t], &[i64t]),
        ("kl_arr_shuffle", &[ptr_ty], &[ptr_ty]),
        ("kl_rand_dec", &[], &[f64t]),
        // জেসন
        ("kl_json_valid", &[ptr_ty], &[i8t]),
        ("kl_json_get_str", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_json_get_num", &[ptr_ty, ptr_ty], &[i64t]),
        ("kl_json_escape", &[ptr_ty], &[ptr_ty]),
        // নেটওয়ার্ক
        ("kl_net_connect", &[ptr_ty, i64t], &[i64t]),
        ("kl_net_send", &[i64t, ptr_ty], &[]),
        ("kl_net_recv", &[i64t, i64t], &[ptr_ty]),
        ("kl_net_close", &[i64t], &[]),
        // ম্যাপ
        ("kl_map_new", &[i64t], &[ptr_ty]),
        ("kl_map_len", &[ptr_ty], &[i64t]),
        ("kl_map_entry_key", &[ptr_ty, i64t], &[i64t]),
        ("kl_map_entry_val_ptr", &[ptr_ty, i64t], &[ptr_ty]),
        ("kl_map_find", &[ptr_ty, i64t], &[ptr_ty]),
        ("kl_map_set_slot", &[ptr_ty, i64t, ptr_ty], &[ptr_ty]),
        ("kl_map_delete", &[ptr_ty, i64t], &[]),
        ("kl_map_keys", &[ptr_ty], &[ptr_ty]),
        ("kl_map_decref", &[ptr_ty], &[]),
        ("kl_map_missing_key", &[], &[]),
        // চেষ্টা / ধরো
        ("kl_try_enter", &[], &[]),
        ("kl_try_exit", &[], &[]),
        ("kl_err_pending", &[], &[i64t]),
        ("kl_err_take", &[], &[ptr_ty]),
        ("kl_err_scratch", &[], &[ptr_ty]),
        ("kl_fail_div_zero", &[], &[]),
        ("kl_match_fail", &[], &[]),
        // UI engine (M4)
        ("kl_ui_begin", &[], &[]),
        ("kl_ui_text", &[ptr_ty], &[]),
        ("kl_ui_button", &[ptr_ty, ptr_ty], &[]),
        ("kl_ui_input", &[], &[]),
        ("kl_ui_canvas", &[i64t, i64t], &[]),
        ("kl_ui_image", &[ptr_ty], &[]),
        ("kl_ui_push", &[i64t], &[]),
        ("kl_ui_pop", &[], &[]),
        ("kl_ui_set_rebuild", &[ptr_ty], &[]),
        ("kl_ui_tick", &[i64t, ptr_ty], &[]),
        ("kl_ui_init", &[ptr_ty], &[]),
        ("kl_ui_show_and_run", &[], &[]),
        ("kl_ui_row_kind", &[], &[i64t]),
        ("kl_ui_col_kind", &[], &[i64t]),
        ("kl_ui_card_kind", &[], &[i64t]),
        ("kl_ui_dialog_kind", &[], &[i64t]),
        ("kl_ui_scroll_kind", &[], &[i64t]),
        // গ্রাফিক্স
        ("kl_g_color", &[i64t, i64t, i64t], &[]),
        ("kl_g_pixel", &[i64t, i64t], &[]),
        ("kl_g_line", &[i64t, i64t, i64t, i64t], &[]),
        ("kl_g_rect", &[i64t, i64t, i64t, i64t], &[]),
        ("kl_g_fillrect", &[i64t, i64t, i64t, i64t], &[]),
        ("kl_g_circle", &[i64t, i64t, i64t], &[]),
        ("kl_g_fillcircle", &[i64t, i64t, i64t], &[]),
        ("kl_g_text", &[i64t, i64t, ptr_ty], &[]),
        ("kl_g_font", &[ptr_ty, i64t], &[]),
        ("kl_g_ellipse", &[i64t, i64t, i64t, i64t], &[]),
        ("kl_g_fillellipse", &[i64t, i64t, i64t, i64t], &[]),
        ("kl_g_path", &[ptr_ty], &[]),
        ("kl_g_polygon", &[ptr_ty], &[]),
        ("kl_g_fillpolygon", &[ptr_ty], &[]),
        ("kl_g_arc", &[i64t, i64t, i64t, i64t, i64t], &[]),
        ("kl_g_sector", &[i64t, i64t, i64t, i64t, i64t], &[]),
        ("kl_g_fillsector", &[i64t, i64t, i64t, i64t, i64t], &[]),
        // কীবোর্ড/মাউস — per-frame polling, see the sema-side comment on
        // `("গ্রাফিক্স", "কী_চাপা_আছে")` for the level-vs-edge contract.
        ("kl_input_key_down", &[i64t], &[i8t]),
        ("kl_input_key_pressed", &[i64t], &[i8t]),
        ("kl_input_mouse_x", &[], &[i64t]),
        ("kl_input_mouse_y", &[], &[i64t]),
        ("kl_input_mouse_down", &[i64t], &[i8t]),
        ("kl_input_mouse_pressed", &[i64t], &[i8t]),
        // ম্যাট্রিক্স
        ("kl_mat_vec_add", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_mat_vec_sub", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_mat_vec_scale", &[ptr_ty, f64t], &[ptr_ty]),
        ("kl_mat_dot", &[ptr_ty, ptr_ty], &[f64t]),
        ("kl_mat_cross", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_mat_norm", &[ptr_ty], &[f64t]),
        ("kl_mat_add", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_mat_sub", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_mat_scale", &[ptr_ty, f64t], &[ptr_ty]),
        ("kl_mat_mul", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_mat_vec_mul", &[ptr_ty, ptr_ty], &[ptr_ty]),
        ("kl_mat_transpose", &[ptr_ty], &[ptr_ty]),
        ("kl_mat_det", &[ptr_ty], &[f64t]),
        ("kl_mat_trace", &[ptr_ty], &[f64t]),
        ("kl_mat_inv", &[ptr_ty], &[ptr_ty]),
        ("kl_mat_identity", &[i64t], &[ptr_ty]),
        ("kl_mat_zeros", &[i64t, i64t], &[ptr_ty]),
        // জ্যামিতি
        ("kl_geo_distance", &[f64t, f64t, f64t, f64t], &[f64t]),
        ("kl_geo_angle", &[f64t, f64t, f64t, f64t], &[f64t]),
        ("kl_geo_rotate", &[f64t, f64t, f64t, f64t, f64t], &[ptr_ty]),
        ("kl_geo_circle_area", &[f64t], &[f64t]),
        ("kl_geo_circle_circumference", &[f64t], &[f64t]),
        ("kl_geo_ellipse_area", &[f64t, f64t], &[f64t]),
        ("kl_geo_ellipse_circumference", &[f64t, f64t], &[f64t]),
        ("kl_geo_triangle_area", &[f64t, f64t, f64t, f64t, f64t, f64t], &[f64t]),
        ("kl_geo_polygon_area", &[ptr_ty], &[f64t]),
        ("kl_geo_sphere_volume", &[f64t], &[f64t]),
        ("kl_geo_sphere_surface", &[f64t], &[f64t]),
        ("kl_geo_cone_volume", &[f64t, f64t], &[f64t]),
        ("kl_geo_cone_surface", &[f64t, f64t], &[f64t]),
        ("kl_geo_cylinder_volume", &[f64t, f64t], &[f64t]),
        ("kl_geo_cylinder_surface", &[f64t, f64t], &[f64t]),
        ("kl_geo_regular_polygon", &[f64t, f64t, f64t, i64t], &[ptr_ty]),
        ("kl_geo_ellipse_points", &[f64t, f64t, f64t, f64t, i64t], &[ptr_ty]),
        ("kl_geo_line_intersect", &[f64t, f64t, f64t, f64t, f64t, f64t, f64t, f64t], &[ptr_ty]),
        ("kl_geo_point_in_polygon", &[f64t, f64t, ptr_ty], &[i8t]),
        // পরিসংখ্যান
        ("kl_stat_sum", &[ptr_ty], &[f64t]),
        ("kl_stat_mean", &[ptr_ty], &[f64t]),
        ("kl_stat_median", &[ptr_ty], &[f64t]),
        ("kl_stat_mode", &[ptr_ty], &[f64t]),
        ("kl_stat_variance", &[ptr_ty], &[f64t]),
        ("kl_stat_stddev", &[ptr_ty], &[f64t]),
        ("kl_stat_covariance", &[ptr_ty, ptr_ty], &[f64t]),
        ("kl_stat_correlation", &[ptr_ty, ptr_ty], &[f64t]),
        ("kl_stat_linreg", &[ptr_ty, ptr_ty], &[ptr_ty]),
        // সাজাও (global builtin)
        ("kl_sort_num", &[ptr_ty], &[ptr_ty]),
        ("kl_sort_dec", &[ptr_ty], &[ptr_ty]),
        ("kl_sort_txt", &[ptr_ty], &[ptr_ty]),
        // সিস্টেম
        ("kl_sys_args", &[], &[ptr_ty]),
        ("kl_sys_env", &[ptr_ty], &[ptr_ty]),
        // সময় — এতদিন Cranelift-এ ওয়্যার করা হয়নি (দেখুন kolom-runtime-এর নোট)
        ("kl_time_now_ms", &[], &[i64t]),
        ("kl_time_clock", &[], &[f64t]),
        ("kl_time_year", &[], &[i64t]),
        ("kl_time_month", &[], &[i64t]),
        ("kl_time_day", &[], &[i64t]),
        ("kl_time_hour", &[], &[i64t]),
        ("kl_time_minute", &[], &[i64t]),
        ("kl_time_second_part", &[], &[i64t]),
        ("kl_time_weekday", &[], &[i64t]),
        ("kl_time_now_str", &[], &[ptr_ty]),
        ("kl_time_format_ms", &[i64t], &[ptr_ty]),
        ("kl_time_sleep_ms", &[i64t], &[]),
    ];
    let mut rt = HashMap::new();
    for (name, params, rets) in stdlib_imports {
        rt.insert(*name, declare_import(&mut module, name, params, rets)?);
    }

    let enum_names: HashSet<String> = prog
        .enums
        .iter()
        .map(|decl| decl.name.name.clone())
        .collect();
    let mut gen = Gen {
        module,
        ptr_ty,
        funcs: HashMap::new(),
        structs: HashMap::new(),
        enum_names,
        enums: HashMap::new(),
        consts: HashMap::new(),
        shared_consts: HashMap::new(),
        shared_const_order: Vec::new(),
        str_counter: 0,
        try_depth: 0,
        try_handlers: Vec::new(),
        print_num,
        print_bool,
        print_text,
        num_to_text,
        rc_incref,
        str_new,
        str_copy,
        str_decref,
        arr_new,
        arr_len,
        arr_get_ptr,
        arr_push,
        arr_push_grow,
        arr_concat,
        arr_decref,
        shared_new,
        shared_payload_ptr,
        shared_decref,
        struct_new,
        struct_decref,
        rt,
    };

    for sdecl in &prog.structs {
        let fields: Vec<(String, Ty)> = sdecl
            .fields
            .iter()
            .map(|(fid, fte)| (fid.name.clone(), gen.resolve_type(fte)))
            .collect();
        let mut dsig = gen.module.make_signature();
        dsig.params.push(AbiParam::new(gen.ptr_ty));
        let drop_id = gen
            .module
            .declare_function(&mangle_drop(&sdecl.name.name), Linkage::Local, &dsig)
            .map_err(|e| e.to_string())?;
        let full_decref_id = gen
            .module
            .declare_function(&mangle_full_decref(&sdecl.name.name), Linkage::Local, &dsig)
            .map_err(|e| e.to_string())?;
        gen.structs.insert(
            sdecl.name.name.clone(),
            StructLayout {
                fields,
                drop_id,
                full_decref_id,
            },
        );
    }

    for edecl in &prog.enums {
        let variants: Vec<EnumVariantLayout> = edecl
            .variants
            .iter()
            .enumerate()
            .map(|(tag, (name, payload))| EnumVariantLayout {
                name: name.name.clone(),
                tag: tag as i64,
                payload: payload.iter().map(|ty| gen.resolve_type(ty)).collect(),
            })
            .collect();
        let max_payload = variants
            .iter()
            .map(|variant| variant.payload.len())
            .max()
            .unwrap_or(0);
        let mut dsig = gen.module.make_signature();
        dsig.params.push(AbiParam::new(gen.ptr_ty));
        let drop_id = gen
            .module
            .declare_function(&mangle_enum_drop(&edecl.name.name), Linkage::Local, &dsig)
            .map_err(|e| e.to_string())?;
        let full_decref_id = gen
            .module
            .declare_function(
                &mangle_enum_full_decref(&edecl.name.name),
                Linkage::Local,
                &dsig,
            )
            .map_err(|e| e.to_string())?;
        gen.enums.insert(
            edecl.name.name.clone(),
            EnumLayout {
                variants,
                max_payload,
                drop_id,
                full_decref_id,
            },
        );
    }

    let field_types: Vec<Ty> = gen
        .structs
        .values()
        .flat_map(|layout| layout.fields.iter().map(|(_, ty)| ty.clone()))
        .collect();
    for ty in &field_types {
        gen.ensure_type_layouts(ty)?;
    }
    let enum_payload_types: Vec<Ty> = gen
        .enums
        .values()
        .flat_map(|layout| {
            layout
                .variants
                .iter()
                .flat_map(|variant| variant.payload.clone())
        })
        .collect();
    for ty in &enum_payload_types {
        gen.ensure_type_layouts(ty)?;
    }

    for c in &prog.consts {
        let ty = gen.resolve_type(&c.ty);
        gen.ensure_type_layouts(&ty)?;
        match ty {
            Ty::Shared(inner) => {
                let data_id = gen
                    .module
                    .declare_data(
                        &format!("__kolom_shared_const_{}", c.name.name),
                        Linkage::Local,
                        true,
                        false,
                    )
                    .map_err(|e| e.to_string())?;
                let mut desc = DataDescription::new();
                desc.define_zeroinit(8);
                gen.module
                    .define_data(data_id, &desc)
                    .map_err(|e| e.to_string())?;
                gen.shared_consts
                    .insert(c.name.name.clone(), (data_id, *inner, c.init.clone()));
                gen.shared_const_order.push(c.name.name.clone());
            }
            _ => {
                gen.consts.insert(c.name.name.clone(), c.init.clone());
            }
        }
    }

    for f in &prog.funcs {
        let params: Vec<Ty> = f.params.iter().map(|p| gen.resolve_type(&p.ty)).collect();
        let ret = gen.resolve_type(&f.ret);
        for ty in params.iter().chain(std::iter::once(&ret)) {
            gen.ensure_type_layouts(ty)?;
        }
        let sig = gen.make_signature(&params, &ret)?;
        let id = gen
            .module
            .declare_function(&mangle(&f.name.name), Linkage::Local, &sig)
            .map_err(|e| e.to_string())?;
        let free_vars: Vec<String> = sema_types
            .free_vars
            .get(&f.name.name)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        gen.funcs.insert(
            f.name.name.clone(),
            FuncInfo {
                id,
                params,
                ret,
                free_vars,
                is_extern: false,
            },
        );
    }

    // এক্সটার্ন ফাংশন — declared as a Cranelift *import* (the symbol is
    // supplied by whatever the final link brings in, same mechanism the
    // hand-written kolom-runtime imports below already use), and dropped
    // into the same `gen.funcs` table as ordinary functions under its
    // *unmangled* name — the exact C symbol the user wrote, since it has to
    // match whatever `#[no_mangle] extern "C" fn ...` actually linked in.
    // No separate call-dispatch path needed: `lower_call` already just does
    // `self.funcs.get(name)` and emits a Cranelift `call` to whatever
    // `FuncId` it finds, Local or Import alike.
    for eb in &prog.externs {
        for ef in &eb.funcs {
            let params: Vec<Ty> = ef.params.iter().map(|p| gen.resolve_type(&p.ty)).collect();
            let ret = gen.resolve_type(&ef.ret);
            for ty in params.iter().chain(std::iter::once(&ret)) {
                gen.ensure_type_layouts(ty)?;
            }
            let sig = gen.make_signature(&params, &ret)?;
            let id = gen
                .module
                .declare_function(&ef.name.name, Linkage::Import, &sig)
                .map_err(|e| e.to_string())?;
            gen.funcs.insert(
                ef.name.name.clone(),
                FuncInfo {
                    id,
                    params,
                    ret,
                    free_vars: vec![],
                    is_extern: true,
                },
            );
        }
    }

    let mut main_sig = gen.module.make_signature();
    main_sig.returns.push(AbiParam::new(types::I32));
    let main_id = gen
        .module
        .declare_function("main", Linkage::Export, &main_sig)
        .map_err(|e| e.to_string())?;

    for f in &prog.funcs {
        gen.lower_func(&f.name.name, &f.params, &f.body)?;
    }

    let app = prog.app.as_ref().ok_or("M4 codegen: `অ্যাপ` ব্লক আবশ্যক")?;

    // A `ডিসপ্লে` block anywhere in the app body makes this a UI program:
    // its widgets move into a generated `kl_build_ui` (re-runnable on state
    // change) and main gains the window/message-loop calls.
    let display = app.body.stmts.iter().find_map(|s| match s {
        Stmt::Display(blk) => Some(blk),
        _ => None,
    });
    let build_ui = match display {
        Some(blk) => {
            let sig = gen.module.make_signature();
            let id = gen
                .module
                .declare_function("kl_build_ui", Linkage::Local, &sig)
                .map_err(|e| e.to_string())?;
            gen.generate_build_ui(id, blk)?;
            Some(id)
        }
        None => None,
    };
    gen.lower_main(main_id, app, build_ui)?;

    let struct_names: Vec<String> = gen.structs.keys().cloned().collect();
    for name in &struct_names {
        gen.generate_struct_drop(name)?;
        gen.generate_struct_full_decref(name)?;
    }
    let enum_names: Vec<String> = gen.enums.keys().cloned().collect();
    for name in &enum_names {
        gen.generate_enum_drop(name)?;
        gen.generate_enum_full_decref(name)?;
    }

    let product = gen.module.finish();
    product.object.write().map_err(|e| e.to_string())
}
