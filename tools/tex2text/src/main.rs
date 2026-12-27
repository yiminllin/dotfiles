use std::io;

use rust_latex_parser::{EqNode, MathFontKind, parse_equation};
use term_maths::{LatexRenderer, MathRenderer, RenderedBlock, layout::layout};

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let input = match args.next() {
        Some(arg) if args.next().is_none() => arg,
        Some(_) => {
            eprintln!("Usage: tex2text [LATEX] (reads stdin without an argument)");
            std::process::exit(2);
        }
        None => io::read_to_string(io::stdin())?,
    };
    for line in compact(&parse_equation(input.trim())).to_string().lines() {
        println!("{}", line.trim_end());
    }
    Ok(())
}

fn compact(node: &EqNode) -> RenderedBlock {
    match node {
        EqNode::Seq(_) => {
            let mut block = RenderedBlock::empty();
            let mut space = false;
            append(node, &mut block, &mut space);
            block
        }
        EqNode::Frac(num, den) => {
            let (num, den) = (compact(num), compact(den));
            let width = num.width().max(den.width()) + 2;
            let bar = RenderedBlock::hline('-', width);
            let top = RenderedBlock::above(&num.center_in(width), &bar, 0);
            RenderedBlock::above(&top, &den.center_in(width), num.height())
        }
        EqNode::Sub(base, sub) => compact(base).beside(&script(sub, '_')),
        EqNode::Sup(base, sup) => compact(base).beside(&script(sup, '^')),
        EqNode::SupSub(base, sup, sub) => compact(base)
            .beside(&script(sub, '_'))
            .beside(&script(sup, '^')),
        _ => layout(node),
    }
}

// Nested sequences can carry the whitespace before and after an operator.
fn append(node: &EqNode, result: &mut RenderedBlock, space: &mut bool) {
    match node {
        EqNode::Seq(children) => {
            for child in children {
                append(child, result, space);
            }
        }
        EqNode::Space(pts) => *space |= *pts > 0.0,
        _ => {
            let block = compact(node);
            if !block.is_empty() {
                if *space && !result.is_empty() {
                    *result = result.beside(&RenderedBlock::from_char(' '));
                }
                *result = result.beside(&block);
                *space = false;
            }
        }
    }
}

fn script(node: &EqNode, marker: char) -> RenderedBlock {
    let node = match node {
        EqNode::MathFont {
            kind: MathFontKind::Roman,
            content,
        } => content,
        _ => node,
    };
    let (plain, small) = if marker == '_' {
        (
            "0123456789+-=()aehijklmnoprstuvx",
            "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₕᵢⱼₖₗₘₙₒₚᵣₛₜᵤᵥₓ",
        )
    } else {
        ("0123456789+-=()iLnT", "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁱᴸⁿᵀ")
    };
    let block = layout(node);
    let text = if block.height() == 1 {
        block.to_string()
    } else {
        LatexRenderer.render(node)
    };
    let mapped: Option<String> = text
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| {
            plain
                .chars()
                .zip(small.chars())
                .find_map(|(from, to)| (from == ch).then_some(to))
        })
        .collect();
    RenderedBlock::from_text(&mapped.unwrap_or_else(|| format!("{marker}{{{}}}", text.trim())))
}
