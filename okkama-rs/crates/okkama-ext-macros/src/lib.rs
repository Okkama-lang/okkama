// SPDX-License-Identifier: MIT OR Apache-2.0
//! ABI-1 descriptors and non-unwinding shims for ordinary Rust functions.
use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{quote, format_ident};
use syn::{parse_macro_input, parse::{Parse, ParseStream}, punctuated::Punctuated, Token, Type, GenericArgument, PathArguments, ReturnType};

fn error(node: impl quote::ToTokens, message: &str) -> syn::Error { syn::Error::new_spanned(node, message) }
fn args(ty: &Type) -> syn::Result<(String, Vec<&Type>)> {
    let Type::Path(p) = ty else { return Err(error(ty, "expected an ABI value type")); };
    let last = p.path.segments.last().unwrap();
    let types = match &last.arguments {
        PathArguments::None => vec![],
        PathArguments::AngleBracketed(a) => a.args.iter().map(|a| match a {
            GenericArgument::Type(t) => Ok(t), _ => Err(error(a, "only type arguments are supported")),
        }).collect::<syn::Result<Vec<_>>>()?,
        _ => return Err(error(ty, "unsupported type arguments")),
    };
    Ok((last.ident.to_string(), types))
}
/// #1300: the SDK's large-byte types (a retained view, a host-adopted block). Their names belong to the SDK since
/// 0.1.1: a state may not take them, and a path to another type of the same name is refused.
const SDK_BYTE_TYPES: [&str; 2] = ["HeldBytes", "HostBytes"];

/// `ty`, if it is one of `SDK_BYTE_TYPES`, is written bare or as `okkama_ext::Name`; any other path ending in the name
/// (`my_crate::HeldBytes`) is another type, which the macros would otherwise read as the SDK's.
fn sdk_byte_type_path(ty: &Type) -> syn::Result<()> {
    let Type::Path(p) = ty else { return Ok(()) };
    let segments: Vec<String> = p.path.segments.iter().map(|s| s.ident.to_string()).collect();
    let Some(last) = segments.last().filter(|last| SDK_BYTE_TYPES.contains(&last.as_str())) else { return Ok(()) };
    let sdk = p.qself.is_none() && (segments.len() == 1 || (segments.len() == 2 && segments[0] == "okkama_ext"));
    if sdk { Ok(()) } else {
        Err(error(ty, &format!("`{last}` belongs to okkama_ext (since 0.1.1): write `{last}` or `okkama_ext::{last}`, or rename this type")))
    }
}
fn signature(ty: &Type) -> syn::Result<String> {
    sdk_byte_type_path(ty)?;
    match ty {
        Type::Reference(r) => signature(&r.elem),
        Type::Slice(s) if matches!(&*s.elem, Type::Path(p) if p.path.is_ident("u8")) => Ok("@byte".into()),
        Type::Tuple(t) if t.elems.is_empty() => Ok("void".into()),
        _ => {
            let (name, types) = args(ty)?;
            if name == "Taken" { return Err(error(ty, TAKEN_PLACE)); }
            let arity = match name.as_str() { "Vec" | "Option" | "Shared" => 1, "BTreeMap" | "Result" => 2, _ => 0 };
            if types.len() != arity { return Err(error(ty, "unsupported generic ABI type")); }
            Ok(match name.as_str() {
                "i64" | "BigInt" => "int".into(), "f64" => "float".into(), "bool" => "bool".into(),
                "u8" => "byte".into(), "char" => "char".into(), "str" | "String" => "string".into(),
                // #1300: the SDK's large-byte types (a retained view, a host-adopted block).
                "HeldBytes" | "HostBytes" => "@byte".into(),
                "Vec" => format!("@{}", signature(types[0])?),
                "BTreeMap" => format!("%{}:{}", signature(types[0])?, signature(types[1])?),
                "Option" => {
                    let inner = signature(types[0])?;
                    if inner.starts_with('?') || inner == "void" { return Err(error(ty, "ABI 1 permits only one Option layer over a value")); }
                    format!("?{inner}")
                }
                "Shared" => signature(types[0])?,
                "Result" => {
                    if args(types[1])?.0 != "Failure" { return Err(error(ty, "native errors must be Failure")); }
                    signature(types[0])?
                }
                "i8" | "i16" | "i32" | "u16" | "u32" | "u64" | "usize" | "isize" | "f32" => return Err(error(ty, "use an ABI scalar: i64, f64, bool, u8 or char")),
                _ => name,
            })
        }
    }
}

/// #1205: the types of a signature that [`signature`] takes for extension states (any name it does not know). A
/// type alias (`type Bytes = Vec<u8>`) is one of them, because a macro sees names, not what they stand for: the
/// shim asserts that each is a `State`, so an alias fails the build at the type instead of the binding at run time.
fn state_types<'a>(ty: &'a Type, out: &mut Vec<&'a Type>) {
    match ty {
        Type::Reference(r) => state_types(&r.elem, out),
        Type::Path(_) => {
            let Ok((name, types)) = args(ty) else { return };
            match name.as_str() {
                "i64" | "BigInt" | "f64" | "bool" | "u8" | "char" | "str" | "String" | "HeldBytes" | "HostBytes" => {}
                "Vec" | "Option" | "Shared" | "BTreeMap" => types.iter().for_each(|inner| state_types(inner, out)),
                "Result" => types.iter().take(1).for_each(|inner| state_types(inner, out)),
                _ => out.push(ty),
            }
        }
        _ => {}
    }
}

const TAKEN_PLACE: &str = "Taken<T> is a whole result: return Taken<T> or Result<Taken<T>, Failure>";

/// #1290: the value type of a result that is `Taken<T>` or `Result<Taken<T>, Failure>` (by last path segments, as
/// the SDK's other types), or None for any other result.
fn taken(result: &Type) -> syn::Result<Option<&Type>> {
    let Ok((name, types)) = args(result) else { return Ok(None) };
    match (name.as_str(), types.as_slice()) {
        ("Taken", [value]) => Ok(Some(value)),
        ("Result", [ok, failure]) if args(ok).is_ok_and(|(n, t)| n == "Taken" && t.len() == 1) => {
            if args(failure)?.0 != "Failure" { return Err(error(result, "native errors must be Failure")); }
            Ok(Some(args(ok)?.1[0]))
        }
        ("Taken", _) => Err(error(result, "Taken takes one value type")),
        _ => Ok(None),
    }
}

/// #1257: `&Cancel` (by its last path segment, as the SDK's other types): the host's cancellation request for a
/// blocking call. The shim lends it for the call and leaves it out of the Okkama signature.
fn is_cancel(arg: &syn::FnArg) -> bool {
    let syn::FnArg::Typed(arg) = arg else { return false };
    let Type::Reference(r) = &*arg.ty else { return false };
    r.mutability.is_none() && matches!(&*r.elem, Type::Path(p) if p.qself.is_none()
        && p.path.segments.last().is_some_and(|s| s.ident == "Cancel" && s.arguments.is_empty()))
}

#[proc_macro_attribute]
pub fn native(attr: TokenStream, item: TokenStream) -> TokenStream {
    let function = parse_macro_input!(item as syn::ItemFn);
    let attr: Tokens = attr.into();
    expand_native(attr, function).unwrap_or_else(syn::Error::into_compile_error).into()
}
fn expand_native(attr: Tokens, f: syn::ItemFn) -> syn::Result<Tokens> {
    let blocking = if attr.is_empty() { false } else if attr.to_string() == "blocking" { true }
        else if attr.to_string() == "release" { false }
        else { return Err(error(attr, "expected #[native], #[native(blocking)] or #[native(release)]")); };
    let release = attr.to_string() == "release";
    if f.sig.asyncness.is_some() || f.sig.unsafety.is_some() || f.sig.abi.is_some() || !f.sig.generics.params.is_empty() || f.sig.variadic.is_some() {
        return Err(error(&f.sig, "native requires a safe, non-generic ordinary Rust function"));
    }
    // #1256: the shim names the SDK by full paths (trait methods too: `ToOwned::to_owned`) and its own locals
    // `__okk_*`, so no name of the user's (a function, a type, an import, a constant) can clash with generated code.
    let name = &f.sig.ident;
    let shim = format_ident!("__okk_{}", name);
    let export = format_ident!("__okk_export_{}", name);
    let result: Type = match &f.sig.output { ReturnType::Default => syn::parse_quote!(()), ReturnType::Type(_, t) => *t.clone() };
    // #1290: a Taken result is written by `Delivery`, which keeps what the host refuses; other results as before.
    let taken_value = taken(&result)?;
    let write_result = if taken_value.is_some() { quote!(::okkama_ext::__private::deliver_now(&__okk_c, __okk_result)) }
        else { quote!(__okk_c.write(__okk_result)) };
    let mut stored_result = quote!(#result);
    let mut store_result = quote!(__okk_result);
    if let Type::Reference(reference) = &result {
        if reference.mutability.is_some() { return Err(error(&result, "native results cannot be mutable references")); }
        match &*reference.elem {
            Type::Path(p) if p.path.is_ident("str") => stored_result = quote!(::std::string::String),
            Type::Slice(s) if matches!(&*s.elem, Type::Path(p) if p.path.is_ident("u8")) => stored_result = quote!(::std::vec::Vec<u8>),
            _ => return Err(error(&result, "state results must own their data")),
        }
        store_result = quote!(::std::borrow::ToOwned::to_owned(__okk_result));
    }
    // Only a blocking function has a cancellation flag; there a `&Cancel` was never a valid state input, while a sync
    // function keeps reading a state named Cancel by reference.
    let cancel = blocking && f.sig.inputs.last().is_some_and(is_cancel);
    let inputs: Vec<_> = f.sig.inputs.iter().take(f.sig.inputs.len() - usize::from(cancel)).collect();
    if let Some(arg) = inputs.iter().find(|arg| blocking && is_cancel(arg)) {
        return Err(error(arg, "`cancel: &Cancel` must be the last parameter"));
    }
    let mut reads = Vec::new(); let mut calls = Vec::new(); let mut names = Vec::new(); let mut types = Vec::new(); let mut signatures = Vec::new();
    for (index, arg) in inputs.iter().copied().enumerate() {
        let syn::FnArg::Typed(arg) = arg else { return Err(error(arg, "native functions cannot have a receiver")); };
        let syn::Pat::Ident(pat) = &*arg.pat else { return Err(error(arg, "native parameters need names")); };
        if pat.subpat.is_some() || pat.by_ref.is_some() { return Err(error(arg, "native parameters need plain names")); }
        names.push(pat.ident.to_string().trim_start_matches("r#").to_owned());
        let var = format_ident!("__okk_arg_{index}");
        let slot = quote!(unsafe { *__okk_a.add(#index) });
        let ty = &arg.ty;
        signatures.push(signature(ty)?);
        match &**ty {
            Type::Reference(r) => {
                let element = &r.elem;
                if r.mutability.is_some() && (signature(element)? == "string" || matches!(&**element, Type::Slice(_))) {
                    return Err(error(ty, "text and byte views are immutable"));
                }
                if matches!(&**element, Type::Path(p) if p.path.is_ident("str")) {
                    if blocking {
                        reads.push(quote!(let #var = ::std::borrow::ToOwned::to_owned(__okk_c.text(#slot)?);));
                        types.push(quote!(::std::string::String)); calls.push(quote!(&#var));
                    } else { reads.push(quote!(let #var = __okk_c.text(#slot)?;)); calls.push(quote!(#var)); }
                } else if matches!(&**element, Type::Slice(_)) {
                    if blocking {
                        reads.push(quote!(let #var = __okk_c.bytes(#slot)?.to_vec();));
                        types.push(quote!(::std::vec::Vec<u8>)); calls.push(quote!(&#var));
                    } else { reads.push(quote!(let #var = __okk_c.bytes(#slot)?;)); calls.push(quote!(#var)); }
                } else {
                    if blocking { return Err(error(ty, "blocking state inputs must be Shared<T>, not references")); }
                    if r.mutability.is_some() {
                        reads.push(quote!(let mut #var = __okk_c.borrow_mut::<#element>(#slot)?;)); calls.push(quote!(&mut *#var));
                    } else { reads.push(quote!(let #var = __okk_c.borrow::<#element>(#slot)?;)); calls.push(quote!(&*#var)); }
                }
            }
            _ => { reads.push(quote!(const _: () = <#ty as ::okkama_ext::__private::Read>::BY_VALUE; let #var: #ty = __okk_c.read(#slot)?;)); calls.push(quote!(#var)); types.push(quote!(#ty)); }
        }
    }
    if cancel { calls.push(quote!(&__okk_cancel)); }
    let release_type = if release {
        let Some(syn::FnArg::Typed(first)) = f.sig.inputs.first() else {
            return Err(error(&f.sig, "#[native(release)] requires a state as its first parameter"));
        };
        match &*first.ty {
            Type::Reference(r) => {
                let ty = &r.elem;
                reads.insert(0, quote!(const _: () = ::core::assert!(!<#ty as ::okkama_ext::__private::State>::SHARED,
                    "shared release requires Shared<T>" );));
                quote!(#ty)
            }
            ty => {
                let (name, types) = args(ty)?;
                if name != "Shared" || types.len() != 1 {
                    return Err(error(ty, "#[native(release)] requires Shared<T>, &T or &mut T"));
                }
                let ty = types[0]; quote!(#ty)
            }
        }
    } else { quote!() };
    let sync_body = if release {
        quote! {
            let __okk_outcome = ::okkama_ext::__private::execute(|| {
                #(#reads)*
                let __okk_result = super::#name(#(#calls),*);
                #write_result
            });
            let __okk_released = __okk_c.release::<#release_type>(unsafe { *__okk_a });
            let __okk_value = __okk_outcome??;
            __okk_released?;
            unsafe { *__okk_out = __okk_value; }
        }
    } else {
        quote! {
            #(#reads)*
            let __okk_result = super::#name(#(#calls),*);
            unsafe { *__okk_out = #write_result?; }
        }
    };
    let arity = names.len();
    let vars: Vec<_> = (0..arity).map(|i| format_ident!("__okk_arg_{i}")).collect();
    let signature = format!("{}({}) -> {}", if blocking { "async " } else { "" }, signatures.join(", "), signature(taken_value.unwrap_or(&result))?);
    let mut states = Vec::new();
    for arg in &inputs {
        if let syn::FnArg::Typed(arg) = arg {
            state_types(&arg.ty, &mut states);
        }
    }
    if let ReturnType::Type(_, ty) = &f.sig.output {
        state_types(taken_value.unwrap_or(ty), &mut states);
    }
    let state_checks = states.iter().map(|ty| {
        quote::quote_spanned!(syn::spanned::Spanned::span(ty) => const _: fn() = __okk_is_state::<#ty>;)
    });
    let sig = syn::LitByteStr::new(format!("{signature}\0").as_bytes(), name.span());
    let params = syn::LitByteStr::new(format!("{}\0", names.join(", ")).as_bytes(), name.span());
    let suffix = format!("@0::{}/{arity}\0", name.to_string().trim_start_matches("r#"));
    let lend_cancel = if cancel {
        quote!(let __okk_cancel = unsafe { ::okkama_ext::__private::cancel(__okk_cancel_raw) };)
    } else { quote!() };
    let publish = if taken_value.is_some() {
        // #1290: delivered means published: the value stays in the job until the host accepted it.
        quote!(unsafe { *__okk_out = ::okkama_ext::__private::complete_taken(&__okk_c, &mut __okk_work.result)?; })
    } else {
        quote! {
            let __okk_result = __okk_work.result.take().ok_or(::okkama_ext::__private::abi::OKK_PANIC)??;
            unsafe { *__okk_out = __okk_c.write(__okk_result)?; }
        }
    };
    let (body, callback) = if !blocking {
        (quote! {
            pub unsafe extern "C" fn sync(__okk_raw: *mut ::okkama_ext::__private::abi::okk_call, __okk_a: *const ::okkama_ext::__private::abi::okk_slot, __okk_out: *mut ::okkama_ext::__private::abi::okk_slot) -> u32 {
                ::okkama_ext::__private::guard(|| {
                    let __okk_c = unsafe { ::okkama_ext::__private::Call::new(__okk_raw) };
                    #sync_body
                    ::core::result::Result::Ok(())
                })
            }
        }, quote!(sync: ::core::option::Option::Some(#shim::sync), r#async: ::std::ptr::null()))
    } else {
        (quote! {
            type __OkkWork = ::okkama_ext::__private::Job<(#(#types,)*), #stored_result>;
            unsafe extern "C" fn prepare(__okk_raw: *mut ::okkama_ext::__private::abi::okk_call, __okk_a: *const ::okkama_ext::__private::abi::okk_slot, __okk_out: *mut *mut ::std::ffi::c_void) -> u32 {
                unsafe { *__okk_out = ::std::ptr::null_mut(); }
                ::okkama_ext::__private::guard(|| {
                    let __okk_c = unsafe { ::okkama_ext::__private::Call::new(__okk_raw) };
                    #(#reads)*
                    unsafe { *__okk_out = ::okkama_ext::__private::job::<_, #stored_result>((#(#vars,)*)); }
                    ::core::result::Result::Ok(())
                })
            }
            unsafe extern "C" fn run(__okk_ptr: *mut ::std::ffi::c_void, __okk_cancel_raw: *const ::okkama_ext::__private::abi::okk_cancel) {
                let __okk_work = unsafe { &mut *__okk_ptr.cast::<__OkkWork>() };
                #lend_cancel
                __okk_work.result = ::core::option::Option::Some(::okkama_ext::__private::execute(|| {
                    let (#(#vars,)*) = __okk_work.args.take().expect("execute once");
                    let __okk_result = super::#name(#(#calls),*);
                    #store_result
                }));
            }
            unsafe extern "C" fn complete(__okk_raw: *mut ::okkama_ext::__private::abi::okk_call, __okk_ptr: *mut ::std::ffi::c_void, __okk_out: *mut ::okkama_ext::__private::abi::okk_slot) -> u32 {
                ::okkama_ext::__private::guard(|| {
                    let __okk_c = unsafe { ::okkama_ext::__private::Call::new(__okk_raw) };
                    let __okk_work = unsafe { &mut *__okk_ptr.cast::<__OkkWork>() };
                    #publish
                    ::core::result::Result::Ok(())
                })
            }
            unsafe extern "C" fn cleanup(__okk_ptr: *mut ::std::ffi::c_void) {
                ::okkama_ext::__private::guard(|| {
                    ::core::mem::drop(unsafe { ::std::boxed::Box::from_raw(__okk_ptr.cast::<__OkkWork>()) });
                    ::core::result::Result::Ok(())
                });
            }
            pub static ASYNC: ::okkama_ext::__private::abi::okk_async = ::okkama_ext::__private::abi::okk_async { prepare, execute: run, complete, drop: cleanup };
        }, quote!(sync: ::core::option::Option::None, r#async: &#shim::ASYNC))
    };
    Ok(quote! {
        #f
        #[doc(hidden)]
        #[allow(non_snake_case, unused_imports, unused_variables)]
        mod #shim {
            // #1256: only the user's names are imported; every SDK helper is named by its full path, so an exported
            // function or a type of the user's (`execute`, `guard`, `job`, `Call`, `std::io::Read`, a `Result` alias)
            // cannot clash with one.
            use super::*;
            fn __okk_is_state<T: ::okkama_ext::__private::State>() {}
            #(#state_checks)*
            #body
        }
        #[allow(unused_macros)]
        macro_rules! #export {
            ($module:literal) => {
                ::okkama_ext::__private::abi::okk_export {
                    symbol: ::core::concat!($module, #suffix).as_ptr().cast(),
                    signature: #sig.as_ptr().cast(), params: #params.as_ptr().cast(), #callback
                }
            };
        }
    })
}

#[proc_macro_attribute]
pub fn state(attr: TokenStream, item: TokenStream) -> TokenStream {
    let s = parse_macro_input!(item as syn::ItemStruct);
    let attr: Tokens = attr.into();
    expand_state(attr, s).unwrap_or_else(syn::Error::into_compile_error).into()
}
/// `#[state]`'s options: `shared`, and `bytes = method` (#1301), in any order, each at most once.
fn state_options(attr: Tokens) -> syn::Result<(bool, Option<syn::Ident>)> {
    use syn::parse::Parser;
    const EXPECTED: &str = "expected #[state], #[state(shared)] or #[state(bytes = method)], or both";
    let (mut shared, mut bytes) = (false, None);
    for option in Punctuated::<syn::Meta, Token![,]>::parse_terminated.parse2(attr)? {
        match &option {
            syn::Meta::Path(p) if p.is_ident("shared") && !shared => shared = true,
            syn::Meta::NameValue(v) if v.path.is_ident("bytes") && bytes.is_none() => match &v.value {
                syn::Expr::Path(p) if p.qself.is_none() && p.path.get_ident().is_some() => bytes = p.path.get_ident().cloned(),
                value => return Err(error(value, "expected `bytes = method`, a method `fn(&self) -> usize` of the state")),
            },
            _ => return Err(error(option, EXPECTED)),
        }
    }
    Ok((shared, bytes))
}
fn expand_state(attr: Tokens, s: syn::ItemStruct) -> syn::Result<Tokens> {
    if !s.generics.params.is_empty() { return Err(error(&s.generics, "state types cannot be generic")); }
    let (shared, bytes) = state_options(attr)?;
    let name = &s.ident;
    // The method is coerced to `fn(&Self) -> usize`: another signature is a type error at its name.
    let native_bytes = match bytes {
        Some(method) => quote::quote_spanned!(method.span() =>
            let __okk_bytes: fn(&Self) -> usize = Self::#method; __okk_bytes(self)),
        None => quote!(0),
    };
    let by_value = if shared {
        quote!(const BY_VALUE: () = ::core::panic!("by-value shared state is unsupported; use #[native(release)] with Shared<T>" );)
    } else { quote!() };
    let check = if shared { quote! { unsafe impl ::okkama_ext::__private::SharedState for #name {} } } else { quote!() };
    Ok(quote! {
        #s
        #check
        impl #name {
            #[doc(hidden)] const __OKK_SHARED: bool = #shared;
            #[doc(hidden)] fn __okk_native_bytes(&self) -> usize { #native_bytes }
        }
        impl ::okkama_ext::__private::Read for #name {
            #by_value
            fn read(__okk_c: &::okkama_ext::__private::Call, __okk_s: ::okkama_ext::__private::abi::okk_slot) -> ::core::result::Result<Self, u32> { __okk_c.take(__okk_s) }
        }
        impl ::okkama_ext::__private::Write for #name {
            fn write(self, __okk_c: &::okkama_ext::__private::Call) -> ::core::result::Result<::okkama_ext::__private::abi::okk_slot, u32> { __okk_c.state(self) }
        }
        impl ::okkama_ext::__private::Deliver for #name {
            fn deliver(self, __okk_c: &::okkama_ext::__private::Call) -> ::core::result::Result<::okkama_ext::__private::abi::okk_slot, (u32, Self)> { __okk_c.state_kept(self) }
        }
    })
}
struct Extension { module: syn::LitStr, functions: Punctuated<syn::Ident, Token![,]>, states: Punctuated<syn::Ident, Token![,]> }
impl Parse for Extension {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let module = input.parse()?; input.parse::<Token![,]>()?;
        let f; syn::bracketed!(f in input);
        let functions = f.parse_terminated(syn::Ident::parse, Token![,])?;
        input.parse::<Token![,]>()?;
        let word: syn::Ident = input.parse()?;
        if word != "states" { return Err(error(word, "expected states: [T, ...]")); }
        input.parse::<Token![:]>()?;
        let s; syn::bracketed!(s in input);
        let states = s.parse_terminated(syn::Ident::parse, Token![,])?;
        if input.peek(Token![,]) { input.parse::<Token![,]>()?; }
        Ok(Self { module, functions, states })
    }
}
#[proc_macro]
pub fn extension(input: TokenStream) -> TokenStream {
    expand_extension(parse_macro_input!(input as Extension)).into()
}

fn expand_extension(Extension { module, functions, states }: Extension) -> proc_macro2::TokenStream {
    if !module.value().split('/').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) {
        return error(module, "invalid extension module path").into_compile_error();
    }
    // #1300: a state may not take the name of an SDK type.
    if let Some(state) = states.iter().find(|state| SDK_BYTE_TYPES.contains(&state.to_string().as_str())) {
        return error(state, &format!("`{state}` belongs to okkama_ext (since 0.1.1) and cannot name a state; rename the state")).into_compile_error();
    }
    // A raw name (`r#box`) is formatted without its `r#`, as `#[native]` names the macro.
    let exports: Vec<_> = functions.iter().map(|f| format_ident!("__okk_export_{}", f)).collect();
    let count = exports.len(); let state_count = states.len();
    let mut descriptors = Vec::new(); let mut implementations = Vec::new();
    for (i, state) in states.iter().enumerate() {
        let name = syn::LitByteStr::new(format!("{state}\0").as_bytes(), state.span());
        descriptors.push(quote!(::okkama_ext::__private::abi::okk_state_type { name: #name.as_ptr().cast(), drop: ::okkama_ext::__private::drop_state::<#state> }));
        implementations.push(quote! {
            unsafe impl ::okkama_ext::__private::State for #state {
                const SHARED: bool = Self::__OKK_SHARED;
                fn descriptor() -> &'static ::okkama_ext::__private::abi::okk_state_type { &__OKK_STATES[#i] }
                fn native_bytes(&self) -> usize { Self::__okk_native_bytes(self) }
            }
        });
    }
    quote! {
        #(#implementations)*
        static __OKK_STATES: [::okkama_ext::__private::abi::okk_state_type; #state_count] = [#(#descriptors),*];
        static __OKK_EXPORTS: [::okkama_ext::__private::abi::okk_export; #count] = [#(#exports!(#module)),*];
        // #1238: public, so it obeys the extension crate's lints; its documentation keeps `missing_docs` quiet.
        /// The descriptor of this native extension, which the Okkama host reads when it loads the library (ABI 1).
        #[unsafe(no_mangle)]
        pub static okkama_extension: ::okkama_ext::__private::abi::okk_extension = ::okkama_ext::__private::abi::okk_extension {
            abi: ::okkama_ext::__private::abi::OKKAMA_EXT_ABI,
            size: ::std::mem::size_of::<::okkama_ext::__private::abi::okk_extension>() as u32,
            name: ::core::concat!(#module, "\0").as_ptr().cast(), exports: __OKK_EXPORTS.as_ptr(), export_count: #count as u32,
            states: __OKK_STATES.as_ptr(), state_count: #state_count as u32,
        };
        /// Receives the extras of an Okkama host that offers them (#1321): the host calls it once, before any other
        /// callback of this library; an older host never does. Always `OKK_OK`. See `okkama_ext::extras`.
        ///
        /// # Safety
        /// Only the host calls it, with its extras table (okkama_ext.h).
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn okkama_extension_attach(__okk_extras: *const ::okkama_ext::__private::abi::okk_extras) -> u32 {
            unsafe { ::okkama_ext::__private::attach(__okk_extras) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn abi_signatures_follow_the_value_table() {
        for (rust, abi) in [("i64", "int"), ("BigInt", "int"), ("f64", "float"), ("bool", "bool"), ("u8", "byte"), ("char", "char"),
            ("&str", "string"), ("String", "string"), ("&[u8]", "@byte"), ("Vec<u8>", "@byte"), ("Vec<Vec<i64>>", "@@int"),
            ("BTreeMap<String, Option<i64>>", "%string:?int"), ("Option<String>", "?string"), ("()", "void"),
            ("&mut Counter", "Counter"), ("Shared<Image>", "Image"), ("Result<Image, Failure>", "Image"),
            ("HeldBytes", "@byte"), ("okkama_ext::HostBytes", "@byte"), ("Result<HostBytes, Failure>", "@byte"), ("Option<HeldBytes>", "?@byte")] {
            assert_eq!(signature(&syn::parse_str::<Type>(rust).unwrap()).unwrap(), abi);
        }
    }
    #[test]
    fn abi_rejects_unrepresentable_signatures_and_borrowed_jobs() {
        for rust in ["Option<Option<i64>>", "Option<()>", "u64", "Result<i64, String>", "Vec<i64, bool>"] {
            assert!(signature(&syn::parse_str::<Type>(rust).unwrap()).is_err(), "{rust}");
        }
        for function in ["fn f(x: &mut Counter) {}", "fn f(x: &Counter) {}"] {
            assert!(expand_native(quote!(blocking), syn::parse_str(function).unwrap()).is_err());
        }
        assert!(expand_native(quote!(), syn::parse_str("unsafe fn f() {}").unwrap()).is_err());
    }
}

#[cfg(test)]
mod extension_tests {
    use super::*;
    /// #1238: the one public item `extension!` adds to the extension's crate is documented, so a crate with
    /// `missing_docs` gets no warning from the SDK.
    #[test]
    fn the_descriptor_is_documented() {
        let tokens = expand_extension(syn::parse_quote!("greet/native", [add], states: [])).to_string();
        let at = tokens.find("pub static okkama_extension").expect(&tokens);
        assert!(tokens[..at].contains("# [doc = r\" The descriptor of this native extension"), "{tokens}");
    }
    /// #1321: `extension!` exports `okkama_extension_attach` under that exact (unmangled) name, documented like the
    /// descriptor, and hands the host's table to the SDK.
    #[test]
    fn the_attach_export_is_generated_and_documented() {
        let tokens = expand_extension(syn::parse_quote!("greet/native", [add], states: [])).to_string();
        let at = tokens.find("pub unsafe extern \"C\" fn okkama_extension_attach (__okk_extras : * const :: okkama_ext :: __private :: abi :: okk_extras) -> u32")
            .expect(&tokens);
        let before = &tokens[tokens.find("pub static okkama_extension").unwrap()..at];
        assert!(before.contains("# [doc = r\" Receives the extras of an Okkama host") && before.contains("# [unsafe (no_mangle)]"), "{tokens}");
        assert!(tokens[at..].contains("unsafe { :: okkama_ext :: __private :: attach (__okk_extras) }"), "{tokens}");
    }
}

#[cfg(test)]
mod cancel_tests {
    use super::*;
    /// #1257: a trailing `&Cancel` of a blocking function is lent by the shim and stays out of the Okkama signature.
    #[test]
    fn a_trailing_cancel_is_not_an_okkama_parameter() {
        let shim = expand_native(quote!(blocking), syn::parse_quote!(fn wait(millis: i64, label: &str, cancel: &Cancel) -> i64 { 0 }))
            .unwrap().to_string();
        assert!(shim.contains("b\"async (int, string) -> int\\0\""), "{shim}");
        assert!(shim.contains("b\"millis, label\\0\""), "{shim}");
        assert!(shim.contains("\"@0::wait/2\\0\""), "{shim}");
        assert!(shim.contains("let __okk_cancel = unsafe { :: okkama_ext :: __private :: cancel (__okk_cancel_raw) }"), "{shim}");
        assert!(shim.contains("super :: wait (__okk_arg_0 , & __okk_arg_1 , & __okk_cancel)"), "{shim}");
        let qualified = expand_native(quote!(blocking), syn::parse_quote!(fn wait(cancel: &okkama_ext::Cancel) {})).unwrap().to_string();
        assert!(qualified.contains("b\"async () -> void\\0\""), "{qualified}");
        // Without one the shim is as before: the flag is not read.
        let plain = expand_native(quote!(blocking), syn::parse_quote!(fn wait(millis: i64) -> i64 { 0 })).unwrap().to_string();
        assert!(!plain.contains("__okk_cancel ="), "{plain}");
    }
    #[test]
    fn cancel_is_only_a_blocking_functions_last_parameter() {
        let early = expand_native(quote!(blocking), syn::parse_quote!(fn wait(cancel: &Cancel, millis: i64) {})).unwrap_err();
        assert_eq!(early.to_string(), "`cancel: &Cancel` must be the last parameter");
        // A sync function has no flag: `&Cancel` stays what it was, a state read by reference.
        let sync = expand_native(quote!(), syn::parse_quote!(fn read(state: &Cancel) -> i64 { 0 })).unwrap().to_string();
        assert!(sync.contains("__okk_is_state :: < Cancel >") && sync.contains("b\"(Cancel) -> int\\0\""), "{sync}");
        assert!(expand_native(quote!(blocking), syn::parse_quote!(fn wait(cancel: &mut Cancel) {})).is_err());
    }
}

#[cfg(test)]
mod release_tests {
    use super::*;
    #[test]
    fn abi_shared_by_value_expands_to_compile_time_rejection() {
        let state = expand_state(quote!(shared), syn::parse_quote!(struct Image;)).unwrap().to_string();
        assert!(state.contains("const BY_VALUE : () = :: core :: panic !"));
        assert!(state.contains("use #[native(release)] with Shared<T>"));
        for attr in [quote!(), quote!(blocking)] {
            let function = expand_native(attr, syn::parse_quote!(fn close(value: Image) {})).unwrap().to_string();
            // #1256: the trait is named by its full path.
            assert!(function.contains("const _ : () = < Image as :: okkama_ext :: __private :: Read > :: BY_VALUE"));
        }
        let plain = expand_state(quote!(), syn::parse_quote!(struct Counter;)).unwrap().to_string();
        assert!(!plain.contains("panic !"));
    }
    #[test]
    fn abi_release_requires_a_state_parameter() {
        for function in ["fn close() {}", "fn close(value: Image) {}", "fn close(value: i64) {}"] {
            assert!(expand_native(quote!(release), syn::parse_str(function).unwrap()).is_err());
        }
        for function in ["fn close(value: Shared<Image>) {}", "fn close(value: &Counter) {}", "fn close(value: &mut Counter) {}"] {
            assert!(expand_native(quote!(release), syn::parse_str(function).unwrap()).is_ok());
        }
    }
}

#[cfg(test)]
mod taken_tests {
    use super::*;
    /// #1290: `Taken<T>` and `Result<Taken<T>, Failure>` publish through `Delivery`, with `T`'s Okkama signature.
    #[test]
    fn a_taken_result_is_published_by_delivery() {
        let blocking = expand_native(quote!(blocking), syn::parse_quote!(fn pop(wait: i64) -> Result<Taken<Option<String>>, Failure> { todo!() }))
            .unwrap().to_string();
        assert!(blocking.contains("b\"async (int) -> ?string\\0\""), "{blocking}");
        assert!(blocking.contains(":: okkama_ext :: __private :: complete_taken (& __okk_c , & mut __okk_work . result)"), "{blocking}");
        assert!(!blocking.contains("__okk_c . write (__okk_result)"), "{blocking}");
        let sync = expand_native(quote!(), syn::parse_quote!(fn pop() -> okkama_ext::Taken<Record> { todo!() })).unwrap().to_string();
        assert!(sync.contains("b\"() -> Record\\0\"") && sync.contains("__okk_is_state :: < Record >"), "{sync}");
        assert!(sync.contains(":: okkama_ext :: __private :: deliver_now (& __okk_c , __okk_result)"), "{sync}");
        // Without a Taken the shims write as before.
        for attr in [quote!(), quote!(blocking)] {
            let plain = expand_native(attr, syn::parse_quote!(fn pop() -> Option<String> { None })).unwrap().to_string();
            assert!(plain.contains("__okk_c . write (__okk_result)") && !plain.contains("deliver"), "{plain}");
        }
    }
    #[test]
    fn taken_is_only_a_whole_result() {
        for function in ["fn f() -> Option<Taken<i64>> { None }", "fn f() -> Vec<Taken<i64>> { vec![] }", "fn f(x: Taken<i64>) {}",
            "fn f() -> Taken<Taken<i64>> { todo!() }"] {
            let error = expand_native(quote!(blocking), syn::parse_str(function).unwrap()).unwrap_err();
            assert_eq!(error.to_string(), TAKEN_PLACE, "{function}");
        }
        assert_eq!(expand_native(quote!(), syn::parse_quote!(fn f() -> Result<Taken<i64>, String> { todo!() })).unwrap_err().to_string(),
            "native errors must be Failure");
        assert!(expand_native(quote!(), syn::parse_quote!(fn f() -> Taken<i64, bool> { todo!() })).is_err());
    }
}

#[cfg(test)]
mod bytes_tests {
    use super::*;
    /// #1301: `bytes = method` names a `fn(&self) -> usize` that the state's size adds; without it the size is the box.
    #[test]
    fn bytes_names_a_method_coerced_to_its_signature() {
        for attr in [quote!(bytes = held), quote!(shared, bytes = held), quote!(bytes = held, shared)] {
            let state = expand_state(attr.clone(), syn::parse_quote!(struct Image(Vec<u8>);)).unwrap().to_string();
            assert!(state.contains("let __okk_bytes : fn (& Self) -> usize = Self :: held ; __okk_bytes (self)"), "{state}");
            assert_eq!(state.contains("SharedState for Image"), attr.to_string().contains("shared"), "{state}");
        }
        let plain = expand_state(quote!(shared), syn::parse_quote!(struct Image;)).unwrap().to_string();
        assert!(plain.contains("fn __okk_native_bytes (& self) -> usize { 0 }"), "{plain}");
        let listed = expand_extension(syn::parse_quote!("pictures", [], states: [Image])).to_string();
        assert!(listed.contains("fn native_bytes (& self) -> usize { Self :: __okk_native_bytes (self) }"), "{listed}");
    }
    #[test]
    fn bytes_takes_one_method_name() {
        let message = |attr: Tokens| expand_state(attr, syn::parse_quote!(struct Image;)).unwrap_err().to_string();
        let bad_value = "expected `bytes = method`, a method `fn(&self) -> usize` of the state";
        assert_eq!(message(quote!(bytes = 4096)), bad_value);
        assert_eq!(message(quote!(bytes = Image::held)), bad_value);
        assert_eq!(message(quote!(bytes = |s| 0)), bad_value);
        let expected = "expected #[state], #[state(shared)] or #[state(bytes = method)], or both";
        for attr in [quote!(bytes), quote!(bytes = a, bytes = b), quote!(shared, shared), quote!(size = held), quote!(owned)] {
            assert_eq!(message(attr.clone()), expected, "{attr}");
        }
    }
}

#[cfg(test)]
mod byte_type_tests {
    use super::*;
    /// #1300 (owner's naming, Fable's guards): the SDK's byte types only bare or under `okkama_ext::`, never another
    /// path ending in their names, and never a state's name.
    #[test]
    fn sdk_byte_types_are_the_sdks_only() {
        for good in ["HeldBytes", "okkama_ext::HeldBytes", "HostBytes", "Result<okkama_ext::HostBytes, Failure>"] {
            assert_eq!(signature(&syn::parse_str::<Type>(good).unwrap()).unwrap(), "@byte", "{good}");
        }
        for bad in ["bytes::HeldBytes", "my::okkama_ext::HostBytes", "::other::HostBytes", "Option<serde::HeldBytes>"] {
            let message = signature(&syn::parse_str::<Type>(bad).unwrap()).unwrap_err().to_string();
            assert!(message.contains("belongs to okkama_ext (since 0.1.1)"), "{bad}: {message}");
        }
        let blocking = expand_native(quote!(blocking), syn::parse_quote!(fn f(value: other::HeldBytes) -> i64 { 0 }));
        assert!(blocking.unwrap_err().to_string().contains("belongs to okkama_ext"));
        for state in ["HeldBytes", "HostBytes"] {
            let name = syn::Ident::new(state, proc_macro2::Span::call_site());
            let tokens = expand_extension(syn::parse_quote!("bytes/native", [], states: [#name])).to_string();
            assert!(tokens.contains("compile_error") && tokens.contains("cannot name a state"), "{tokens}");
        }
        // Other names, `Bytes` among them, are the extension's own as before.
        assert_eq!(signature(&syn::parse_str::<Type>("Bytes").unwrap()).unwrap(), "Bytes");
    }
}
