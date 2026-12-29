//! Compile-time adapters for the SDK.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{ToTokens, format_ident, quote};
use sha2::{Digest, Sha256};
use syn::{
    Attribute, Data, DeriveInput, Error, Expr, Fields, FnArg, ItemFn, LitStr, Path, Result, Token,
    Type,
    parse::{Parse, ParseStream},
    parse_macro_input,
    punctuated::Punctuated,
};

fn finish(r: Result<Tokens>) -> TokenStream {
    r.unwrap_or_else(Error::into_compile_error).into()
}
fn attr<'a>(attrs: &'a [Attribute], key: &str) -> Result<&'a Attribute> {
    optional_attr(attrs, key)?.ok_or_else(|| {
        Error::new(
            proc_macro2::Span::call_site(),
            format!("expected #[{key}(...)]"),
        )
    })
}
fn optional_attr<'a>(attrs: &'a [Attribute], key: &str) -> Result<Option<&'a Attribute>> {
    let mut entries = attrs.iter().filter(|a| a.path().is_ident(key));
    let first = entries.next();
    if let Some(duplicate) = entries.next() {
        return Err(Error::new_spanned(duplicate, "duplicate attribute"));
    }
    Ok(first)
}
fn identifier(id: LitStr) -> Result<LitStr> {
    if id.value().trim().is_empty() {
        return Err(Error::new_spanned(id, "expected a nonempty identifier"));
    }
    Ok(id)
}
fn fields(d: &DeriveInput) -> Result<&syn::FieldsNamed> {
    if !d.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &d.generics,
            "derive requires a concrete module type",
        ));
    }
    if let Data::Struct(s) = &d.data
        && let Fields::Named(f) = &s.fields
    {
        return Ok(f);
    }
    Err(Error::new_spanned(d, "expected a struct with named fields"))
}
#[proc_macro_derive(GameModule, attributes(module))]
pub fn derive_module(input: TokenStream) -> TokenStream {
    let d = parse_macro_input!(input as DeriveInput);
    finish(module(&d))
}
fn module(d: &DeriveInput) -> Result<Tokens> {
    let name = &d.ident;
    let fields = fields(d)?;
    let ty = |key: &str| {
        fields
            .named
            .iter()
            .find(|f| f.ident.as_ref().is_some_and(|id| id == key))
            .map(|f| &f.ty)
            .ok_or_else(|| Error::new_spanned(name, format!("module requires field {key}")))
    };
    let (state, config, assets) = (ty("state")?, ty("config")?, ty("assets")?);
    let mut id: Option<LitStr> = None;
    let mut priority: Expr = syn::parse_quote!(0);
    let (mut page, mut observation, mut goal): (Type, Type, Type) = (
        syn::parse_quote!(()),
        syn::parse_quote!(()),
        syn::parse_quote!(()),
    );
    let mut handlers = Vec::<Path>::new();
    let mut requires = Vec::<Path>::new();
    let mut seen = std::collections::HashSet::new();
    let mut functions = Vec::<Path>::new();
    let mut names = std::collections::HashSet::new();
    attr(&d.attrs, "module")?.parse_nested_meta(|m| {
        if !seen.insert(m.path.to_token_stream().to_string()) {
            return Err(m.error("duplicate module option"));
        }
        if m.path.is_ident("id") {
            id = Some(m.value()?.parse()?);
        } else if m.path.is_ident("priority") {
            priority = m.value()?.parse()?
        } else if m.path.is_ident("page") {
            page = m.value()?.parse()?
        } else if m.path.is_ident("observation") {
            observation = m.value()?.parse()?
        } else if m.path.is_ident("goal") {
            goal = m.value()?.parse()?
        } else if m.path.is_ident("requires") {
            let mut deps = std::collections::HashSet::new();
            m.parse_nested_meta(|n| {
                if !deps.insert(n.path.to_token_stream().to_string()) {
                    return Err(n.error("duplicate module dependency"));
                }
                if n.path.is_ident(name) {
                    return Err(n.error("a module cannot require itself"));
                }
                requires.push(n.path);
                Ok(())
            })?;
        } else if m.path.is_ident("handlers") {
            m.parse_nested_meta(|n| {
                let mut p = n.path;
                functions.push(p.clone());
                let item = p.segments.last_mut().unwrap();
                if !names.insert(item.ident.to_string()) {
                    return Err(Error::new_spanned(&item.ident, "duplicate handler"));
                }
                item.ident = format_ident!("__sdk_{}", item.ident);
                handlers.push(p);
                Ok(())
            })?
        } else {
            return Err(m.error("unknown module option"));
        }
        Ok(())
    })?;
    let id = identifier(id.ok_or_else(|| Error::new_spanned(name, "module id is required"))?)?;
    Ok(quote! {
    impl ::sdk::runtime::behavior::GameModule for #name{
    type State=#state;type Assets=#assets;type Config=#config;
    type Page=#page;type Observation=#observation;type Goal=#goal;
    const ID:&'static str=#id;const PRIORITY:i32=#priority;
    fn parts(&mut self)->(&mut Self::State,&Self::Assets,&Self::Config){(&mut self.state,&self.assets,&self.config)}
    fn requirements()->Vec<::sdk::runtime::behavior::Requirement>{vec![#(::sdk::runtime::behavior::Requirement::of::<#requires>()),*]}
    fn handlers()->Vec<::sdk::runtime::behavior::Handler<Self>>{vec![#(#handlers!(Self,#functions)),*]}
    }
    })
}
fn id_attr(d: &DeriveInput, key: &str) -> Result<LitStr> {
    let mut id = None;
    attr(&d.attrs, key)?.parse_nested_meta(|m| {
        if m.path.is_ident("id") && id.is_none() {
            id = Some(m.value()?.parse()?);
            Ok(())
        } else {
            Err(m.error("expected id"))
        }
    })?;
    identifier(id.ok_or_else(|| Error::new_spanned(&d.ident, "missing id"))?)
}
#[proc_macro_derive(Game, attributes(game))]
pub fn game(input: TokenStream) -> TokenStream {
    let d = parse_macro_input!(input as DeriveInput);
    finish((|| {
        let name = &d.ident;
        let f = fields(&d)?;
        let first = &f
            .named
            .first()
            .ok_or_else(|| Error::new_spanned(name, "game must contain modules"))?
            .ty;
        let names = f.named.iter().map(|s| &s.ident);
        let mut id: Option<LitStr> = None;
        let mut scenes = Vec::<(Path, Expr)>::new();
        let mut seen = std::collections::HashSet::new();
        attr(&d.attrs, "game")?.parse_nested_meta(|m| {
            if m.path.is_ident("id") && id.is_none() {
                id = Some(m.value()?.parse()?);
            } else if m.path.is_ident("scenes") {
                m.parse_nested_meta(|n| {
                    if !seen.insert(n.path.to_token_stream().to_string()) {
                        return Err(n.error("duplicate scene type"));
                    }
                    let page = n.value()?.parse()?;
                    scenes.push((n.path, page));
                    Ok(())
                })?;
            } else {
                return Err(m.error("expected unique game id and scenes"));
            }
            Ok(())
        })?;
        let id = identifier(id.ok_or_else(|| Error::new_spanned(name, "game id is required"))?)?;
        let registrations = scenes
            .iter()
            .map(|(ty, page)| quote! {s.register_scene::<#ty>(#page)?;});
        Ok(quote! {
        impl ::sdk::runtime::behavior::Game for #name{
        type Page=<#first as ::sdk::runtime::behavior::GameModule>::Page;
        type Observation=<#first as ::sdk::runtime::behavior::GameModule>::Observation;
        type Goal=<#first as ::sdk::runtime::behavior::GameModule>::Goal;
        const ID:&'static str=#id;
        fn assemble(self)->::sdk::runtime::behavior::Assembly<Self>{
        let mut s=::sdk::runtime::behavior::Schedule::default();
        #(#registrations)*
        #(s.mount(self.#names)?;)*
        Ok(s)
        }
        }
        })
    })())
}
#[proc_macro_derive(Scene, attributes(scene))]
pub fn scene(input: TokenStream) -> TokenStream {
    let d = parse_macro_input!(input as DeriveInput);
    let name = &d.ident;
    finish(id_attr(&d, "scene").map(
        |id| quote! {impl ::sdk::runtime::behavior::Scene for #name{const ID:&'static str=#id;}},
    ))
}
#[proc_macro_derive(Intent, attributes(output))]
pub fn intent_type(input: TokenStream) -> TokenStream {
    let d = parse_macro_input!(input as DeriveInput);
    let name = &d.ident;
    let output = optional_attr(&d.attrs, "output").and_then(|attribute| match attribute {
        Some(a) => a.parse_args::<Type>(),
        None => Ok(syn::parse_quote!(())),
    });
    finish(output.map(
        |output| quote! {impl ::sdk::runtime::behavior::Intent for #name{type Output=#output;}},
    ))
}
#[proc_macro_derive(AssetBundle, attributes(assets, asset))]
pub fn bundle(input: TokenStream) -> TokenStream {
    let d = parse_macro_input!(input as DeriveInput);
    finish((|| {
        let name = &d.ident;
        let mut ns: Option<LitStr> = None;
        let mut version = 1u32;
        attr(&d.attrs, "assets")?.parse_nested_meta(|m| {
            if m.path.is_ident("namespace") {
                ns = Some(m.value()?.parse()?)
            } else if m.path.is_ident("version") {
                version = m.value()?.parse::<syn::LitInt>()?.base10_parse()?
            } else {
                return Err(m.error("unknown asset option"));
            }
            Ok(())
        })?;
        let ns = ns.ok_or_else(|| Error::new_spanned(name, "missing namespace"))?;
        let mut values = vec![];
        let root = std::path::PathBuf::from(
            std::env::var_os("CARGO_MANIFEST_DIR")
                .ok_or_else(|| Error::new_spanned(name, "no manifest directory"))?,
        );
        for f in &fields(&d)?.named {
            let field = &f.ident;
            let path = attr(&f.attrs, "asset")?.parse_args::<LitStr>()?;
            let relative = std::path::PathBuf::from(path.value());
            if relative
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            {
                return Err(Error::new_spanned(
                    path,
                    "expected file relative to crate root",
                ));
            }
            let bytes =
                std::fs::read(root.join(relative)).map_err(|e| Error::new_spanned(&path, e))?;
            let digest = Sha256::digest(bytes);
            let hash = digest.iter();
            values.push(quote! {#field: ::sdk::vision::assets::Asset{
            namespace:#ns,name:stringify!(#field),version:#version,
            key: ::sdk::vision::assets::AssetKey{digest:[#(#hash),*],variant:0},
            bytes:include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/",#path))
            }});
        }
        Ok(quote! {impl ::sdk::vision::assets::AssetBundle for #name{
        fn embedded()->Self{Self{#(#values),*}}
        }})
    })())
}

struct Args {
    trigger: Expr,
    priority: Expr,
    page_priority: Expr,
    page: Option<Expr>,
}
impl Parse for Args {
    fn parse(s: ParseStream<'_>) -> Result<Self> {
        let expr = Punctuated::<Expr, Token![,]>::parse_terminated(s)?;
        let mut it = expr.into_iter();
        let trigger = it.next().ok_or_else(|| s.error("expected a trigger"))?;
        let mut args = Self {
            trigger,
            priority: syn::parse_quote!(0),
            page_priority: syn::parse_quote!(0),
            page: None,
        };
        let mut seen = std::collections::HashSet::new();
        for opt in it {
            if let Expr::Assign(set) = opt
                && let Expr::Path(key) = *set.left
            {
                if !seen.insert(key.path.to_token_stream().to_string()) {
                    return Err(Error::new_spanned(key, "duplicate handler option"));
                }
                if key.path.is_ident("priority") {
                    args.priority = *set.right;
                    continue;
                }
                if key.path.is_ident("page_priority") {
                    args.page_priority = *set.right;
                    continue;
                }
                if key.path.is_ident("page") {
                    args.page = Some(*set.right);
                    continue;
                }
                return Err(Error::new_spanned(key, "unknown handler option"));
            }
            return Err(s.error("expected priority, page or page_priority"));
        }
        if seen.contains("page_priority") && args.page.is_none() {
            return Err(Error::new_spanned(
                args.page_priority,
                "page_priority requires page",
            ));
        }
        Ok(args)
    }
}

fn handler(attr: TokenStream, input: TokenStream, mode: &str) -> TokenStream {
    let f = parse_macro_input!(input as ItemFn);
    let Args {
        trigger,
        priority,
        page_priority,
        page,
    } = parse_macro_input!(attr as Args);
    finish((|| {
        let name = &f.sig.ident;
        if f.sig.asyncness.is_some()
            || f.sig.unsafety.is_some()
            || !f.sig.generics.params.is_empty()
        {
            return Err(Error::new_spanned(
                &f.sig,
                "handlers must be synchronous, safe and concrete; submit owned background work separately",
            ));
        }
        let mut params = vec![];
        let mut mutable = false;
        let mut read = false;
        let mut deps = Vec::new();
        for arg in &f.sig.inputs {
            let FnArg::Typed(typed) = arg else {
                return Err(Error::new_spanned(arg, "receiver is unsupported"));
            };
            let Type::Path(path) = typed.ty.as_ref() else {
                return Err(Error::new_spanned(
                    &typed.ty,
                    "expected a scoped dependency type",
                ));
            };
            let key = path.path.segments.last().unwrap().ident.to_string();
            let access = match key.as_str() {
                "Write" if !mutable && !read => {
                    mutable = true;
                    key
                }
                "Read" if !mutable => {
                    read = true;
                    key
                }
                "Read" | "Write" => {
                    return Err(Error::new_spanned(
                        arg,
                        "overlapping exclusive state access",
                    ));
                }
                "Assets" | "Config" | "Observed" | "Stamp" | "Clock" | "Capabilities" | "Frame" => {
                    key
                }
                "Option" if matches!(&path.path.segments.last().unwrap().arguments,syn::PathArguments::AngleBracketed(a) if matches!(a.args.first(),Some(syn::GenericArgument::Type(Type::Path(p))) if p.path.segments.last().is_some_and(|s|s.ident=="Frame"))) => {
                    "OptionalFrame".into()
                }
                _ => return Err(Error::new_spanned(&typed.ty, "unsupported dependency")),
            };
            let item = format_ident!("{access}");
            deps.push(quote!(::sdk::runtime::behavior::deps::#item));
            params.push(format_ident!("arg{}", params.len()));
        }
        if params.len() > 12 {
            return Err(Error::new_spanned(
                &f.sig.inputs,
                "at most twelve handler dependencies",
            ));
        }
        let decl = format_ident!("__sdk_{}", name);
        let on = match mode {
            "when" => quote! {::sdk::runtime::behavior::Trigger::When(#trigger)},
            "on" => quote! {::sdk::runtime::behavior::Trigger::On(|event|event==#trigger)},
            _ => quote! {::sdk::runtime::behavior::Trigger::Intent(#trigger)},
        };
        let page = page.map(|v| quote!(.page(#v,#page_priority)));
        let invoke = if mode == "intent" {
            quote! {::sdk::runtime::behavior::Effect::Decision($func(#(#params),*))}
        } else {
            quote! {::sdk::runtime::behavior::Reaction::effect($func(#(#params),*))}
        };
        Ok(quote! {
        #f
        #[doc(hidden)]
        macro_rules! #decl{
        ($module:ty,$func:path)=>{{
        ::sdk::runtime::behavior::Handler::<$module>::bind::<(#(#deps,)*)>(
            stringify!(#name),#on,|(#(#params,)*)|{#invoke}).priority(#priority)#page
        }}
        }
        #[allow(unused_imports)]
        pub(crate) use #decl;
        })
    })())
}
#[proc_macro_attribute]
pub fn when(a: TokenStream, i: TokenStream) -> TokenStream {
    handler(a, i, "when")
}
#[proc_macro_attribute]
pub fn on(a: TokenStream, i: TokenStream) -> TokenStream {
    handler(a, i, "on")
}
#[proc_macro_attribute]
pub fn intent(a: TokenStream, i: TokenStream) -> TokenStream {
    handler(a, i, "intent")
}
