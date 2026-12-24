//! The proc macros of `eaux-static-format`. Use them through that crate.

mod parse;

use parse::{Align, ArgRef, Conversion, Piece, Spec, parse};
use proc_macro::TokenStream;
use proc_macro2::{Ident, Span, TokenStream as Tokens};
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::{Error, Expr, LitStr, Token};

struct Input {
    format: LitStr,
    args: Vec<(Option<Ident>, Expr)>,
}

impl Parse for Input {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let format = input.parse()?;
        let mut args: Vec<(Option<Ident>, Expr)> = Vec::new();
        while !input.is_empty() {
            input.parse::<Token![,]>()?;
            if input.is_empty() {
                break;
            }
            // A keyword can be a name too.
            let named =
                input.peek(Ident::peek_any) && input.peek2(Token![=]) && !input.peek2(Token![==]);
            let name = if named {
                let name = input.call(Ident::parse_any)?.unraw();
                input.parse::<Token![=]>()?;
                Some(name)
            } else {
                None
            };
            let value = input.parse()?;
            match &name {
                Some(name) if args.iter().any(|(n, _)| n.as_ref() == Some(name)) => {
                    return Err(Error::new(
                        name.span(),
                        format!("duplicate argument named `{name}`"),
                    ));
                }
                None if args.iter().any(|(n, _)| n.is_some()) => {
                    return Err(Error::new_spanned(
                        &value,
                        "positional arguments cannot follow named arguments",
                    ));
                }
                _ => {}
            }
            args.push((name, value));
        }
        Ok(Self { format, args })
    }
}

struct WriteInput {
    out: Expr,
    rest: Input,
}

impl Parse for WriteInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let out = input.parse()?;
        input.parse::<Token![,]>()?;
        Ok(Self {
            out,
            rest: input.parse()?,
        })
    }
}

/// `sformat!("...", args)`: like `format!`, returns a `String`.
#[proc_macro]
pub fn sformat(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as Input);
    expand(&input, None)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

/// `swrite!(&mut string, "...", args)`: appends to a `String`.
#[proc_macro]
pub fn swrite(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as WriteInput);
    expand(&input.rest, Some(&input.out))
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand(input: &Input, destination: Option<&Expr>) -> syn::Result<Tokens> {
    let span = input.format.span();
    let fail = |message: String| Error::new(span, message);
    let pieces = parse(&input.format.value()).map_err(fail)?;

    let mut values: Vec<Tokens> = input
        .args
        .iter()
        .map(|(_, expr)| quote!(&(#expr)))
        .collect();
    let explicit = values.len();
    let mut used = vec![false; explicit];
    let mut captured: Vec<(String, usize)> = Vec::new();
    let mut next = 0;
    let out = Ident::new("__out", Span::mixed_site());
    let binding = |index: usize| format_ident!("__arg{}", index, span = Span::mixed_site());

    let mut statements = Vec::new();
    for piece in &pieces {
        let (arg, spec) = match piece {
            Piece::Literal(text) => {
                statements.push(quote!(#out.push_str(#text);));
                continue;
            }
            Piece::Field { arg, spec } => (arg, spec),
        };
        let index = match arg {
            ArgRef::Next => {
                next += 1;
                next - 1
            }
            ArgRef::Index(index) => *index,
            ArgRef::Name(name) => {
                let named = input
                    .args
                    .iter()
                    .position(|(n, _)| n.as_ref().is_some_and(|n| n == name));
                match named.or_else(|| captured.iter().find(|c| c.0 == *name).map(|c| c.1)) {
                    Some(index) => index,
                    None => {
                        let ident = captured_ident(name, span);
                        values.push(quote!(&#ident));
                        used.push(false);
                        captured.push((name.clone(), values.len() - 1));
                        values.len() - 1
                    }
                }
            }
        };
        // An index or a `{}` may refer only to what the caller passed.
        if !matches!(arg, ArgRef::Name(_)) && index >= explicit {
            return Err(fail(format!(
                "the format string refers to argument {index}, but {explicit} were passed"
            )));
        }
        used[index] = true;
        statements.push(field(&binding(index), spec, &out));
    }
    if let Some(unused) = used.iter().position(|used| !used) {
        return Err(Error::new_spanned(
            &input.args[unused].1,
            "argument never used",
        ));
    }

    let bindings: Vec<Ident> = (0..values.len()).map(binding).collect();
    let body = match destination {
        None => {
            let capacity = estimated_capacity(&pieces);
            quote! {
                let mut __string = ::std::string::String::with_capacity(#capacity);
                let #out = &mut __string;
                #(#statements)*
                __string
            }
        }
        Some(_) => quote!(#(#statements)*),
    };
    let body = quote! {
        match (#(#values,)*) {
            (#(#bindings,)*) => { #body }
        }
    };
    Ok(match destination {
        None => body,
        Some(destination) => quote! {
            {
                let #out: &mut ::std::string::String = #destination;
                #body
            }
        },
    })
}

/// The variable that a name in the string captures. As `format!` does, a keyword becomes a
/// raw identifier, unless it is one of those that cannot be.
fn captured_ident(name: &str, span: Span) -> Ident {
    let cannot_be_raw = matches!(name, "self" | "Self" | "super" | "crate");
    // `syn` does not count `gen`, a keyword since the 2024 edition.
    let keyword = name == "gen" || syn::parse_str::<Ident>(name).is_err();
    if keyword && !cannot_be_raw {
        Ident::new_raw(name, span)
    } else {
        Ident::new(name, span)
    }
}

fn field(value: &Ident, spec: &Spec, out: &Ident) -> Tokens {
    let private = quote!(::eaux_static_format::__private);
    let padding = spec.padded().then(|| {
        let fill = spec.fill.unwrap_or(' ');
        let align = match spec.align {
            None => quote!(::core::option::Option::None),
            Some(align) => {
                let align = match align {
                    Align::Left => quote!(Left),
                    Align::Center => quote!(Center),
                    Align::Right => quote!(Right),
                };
                quote!(::core::option::Option::Some(#private::Align::#align))
            }
        };
        let (zero, width) = (spec.zero, spec.width);
        quote!(&#private::Pad { fill: #fill, align: #align, zero: #zero, width: #width })
    });
    let (name, precision) = match spec.conversion {
        Conversion::Hex => ("hex", None),
        Conversion::Precise(precision) => ("precise", Some(precision)),
        Conversion::Display => ("display", None),
    };
    let name = match padding {
        Some(_) => format_ident!("{}_padded", name),
        None => format_ident!("{}", name),
    };
    let precision = precision.map(|p| quote!(, #p));
    let padding = padding.map(|p| quote!(, #p));
    quote!(#private::#name(#value, #out #precision #padding);)
}

/// The initial capacity that `format!` picks (`Arguments::estimated_capacity` in `core`), so
/// that the two start from the same allocation.
fn estimated_capacity(pieces: &[Piece]) -> usize {
    let length: usize = pieces
        .iter()
        .map(|p| match p {
            Piece::Literal(text) => text.len(),
            Piece::Field { .. } => 0,
        })
        .sum();
    let has_fields = pieces.iter().any(|p| matches!(p, Piece::Field { .. }));
    if !has_fields {
        length
    } else if matches!(pieces.first(), Some(Piece::Field { .. })) && length < 16 {
        0
    } else {
        length * 2
    }
}
