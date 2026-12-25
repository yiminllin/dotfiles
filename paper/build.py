#!/usr/bin/env python3
"""Generate the checked-in Paper adapters (Python 3.11+)."""

import argparse
import json
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PORTS = ROOT / ".config/paper"
DATA = tomllib.loads((ROOT / "palette.toml").read_text())
C = DATA["colors"]
ANSI = DATA["terminal"]["ansi"]


def groups(spec):
    for row in spec.strip().splitlines():
        value, *names = row.split()
        for name in names:
            yield name, value


def colors(spec):
    return {name: C[token] for name, token in groups(spec)}


def kitty():
    options = colors("""
        paper background cursor_text_color active_tab_foreground
        ink foreground
        ink_strong cursor selection_foreground
        selection selection_background
        green active_tab_background
        surface inactive_tab_background tab_bar_background
        secondary inactive_tab_foreground
    """)
    options.update({f"color{i}": C[token] for i, token in enumerate(ANSI)})
    return "background_opacity 1\n" + "".join(f"{key} {value}\n" for key, value in options.items())


def tmux():
    styles = """
        status-style ink/surface
        window-status-style secondary/surface
        window-status-current-style paper/green
        pane-border-style border/-
        pane-active-border-style blue/-
        message-style ink/surface_alt
        message-command-style ink/surface_alt
        mode-style ink_strong/selection
        popup-style ink/paper
        popup-border-style border_strong/paper
    """
    output = []
    for option, style in (row.split() for row in styles.strip().splitlines()):
        fg, bg = style.split("/")
        flags = "-gq" if option.startswith("popup-") else "-g"
        output.append(f"set {flags} {option} 'fg={C[fg]}" + (f",bg={C[bg]}" if bg != "-" else "") + "'")
    output.extend([
        f"set -g @paper-window-current '#[fg={C['surface']},bg={C['green']}]#[fg={C['paper']}] #I#F  #W #[fg={C['green']},bg={C['surface']}]#[default]'",
        f"set -g @paper-popup-title '{C['orange']}'",
    ])
    return "\n".join(output) + "\n"


def nvim():
    highlights = """
        ink/paper Normal NormalNC NormalSB DiffviewNormal
        -/paper SignColumn FoldColumn
        muted/paper LineNr
        ink/cursor_line CursorLineNr
        -/cursor_line CursorLine DiffviewCursorLine
        paper/ink_strong Cursor lCursor
        paper EndOfBuffer
        disabled NonText Whitespace
        border WinSeparator VertSplit SnacksIndent
        ink/surface NormalFloat Pmenu StatusLine TabLineFill WinBar DiffviewStatusLine
        muted/surface StatusLineNC TabLine WinBarNC DiffviewStatusLineNC DiffviewDiffDeleteDim DiffviewDiffFiller Folded
        border_strong/surface FloatBorder
        orange FloatTitle
        ink_strong/selection Visual PmenuSel QuickFixLine TabLineSel SnacksPickerListCursorLine
        -/surface_alt PmenuSbar
        -/border_strong PmenuThumb
        ink_strong/amber_wash Search
        ink_strong/amber_wash/bold,underline CurSearch IncSearch
        blue/-/underline Underlined @markup.link @markup.link.url
        blue Title Statement Keyword Conditional Repeat Exception Include @keyword @keyword.control
        teal Function @function @function.call @function.method @function.method.call @function.macro @function.builtin @lsp.type.function.rust @lsp.type.method.rust @lsp.type.macro.rust
        orange Type Structure Typedef @type @type.builtin @type.definition @constructor @module @lsp.type.type.rust @lsp.type.struct.rust @lsp.type.enum.rust @lsp.type.enumMember.rust @lsp.type.interface.rust @lsp.type.trait.rust @lsp.type.typeAlias.rust @lsp.type.typeParameter.rust @lsp.type.lifetime.rust @lsp.type.selfTypeKeyword.rust @type.qualifier.rust @constant.builtin.rust
        amber Constant Number Float Boolean PreProc Special @constant @number @boolean @attribute @string.escape @lsp.type.const.rust @lsp.type.static.rust @lsp.type.attribute.rust @lsp.type.builtinAttribute.rust @lsp.type.derive.rust @lsp.typemod.variable.constant.rust
        green String Character @string @character
        ink Identifier Operator @operator @variable @variable.parameter @variable.member @variable.builtin @lsp.type.variable.rust @lsp.type.parameter.rust @lsp.type.property.rust @lsp.type.selfKeyword.rust
        secondary Delimiter @punctuation @punctuation.delimiter @punctuation.bracket
        muted Comment @comment DiffviewNonText DiffviewReviewCommentSign DiffviewReviewPanelViewed DiffviewReviewStatusMuted
        red DiagnosticError Error ErrorMsg GitSignsDelete
        amber DiagnosticWarn WarningMsg
        blue DiagnosticInfo DiffviewFolderSign SnacksIndentScope SnacksPickerMatch WhichKey OilDir Directory
        teal DiagnosticHint
        green DiagnosticOk GitSignsAdd
        amber Changed diffChanged GitSignsChange
        green Added diffAdded
        red Removed diffRemoved
        red/red_wash DiagnosticVirtualTextError DiagnosticVirtualLinesError
        amber/amber_wash DiagnosticVirtualTextWarn DiagnosticVirtualLinesWarn
        red/- DiffviewReviewGuideHigh
        orange/- DiffviewReviewGuideMedium
        amber/- DiffviewReviewGuideLow
        muted/- DiffviewReviewGuideInfo
        blue/blue_wash DiagnosticVirtualTextInfo DiagnosticVirtualLinesInfo
        teal/teal_wash DiagnosticVirtualTextHint DiagnosticVirtualLinesHint
        green/green_wash DiagnosticVirtualTextOk
        red/-/underline DiagnosticUnderlineError
        amber/-/underline DiagnosticUnderlineWarn
        blue/-/underline DiagnosticUnderlineInfo
        teal/-/underline DiagnosticUnderlineHint
        green/-/underline DiagnosticUnderlineOk
        -/green_wash DiffAdd
        -/review_added DiffviewDiffAdd
        -/red_wash DiffDelete DiffviewDiffDelete DiffviewReviewBeforeLine
        -/review_removed DiffviewReviewRemovedLine
        -/amber_wash DiffChange DiffviewDiffChange
        -/blue_wash DiffviewReviewSourceRange
        -/paper SnacksDiffContext
        muted/surface SnacksDiffContextLineNr
        green/green_wash SnacksDiffAddLineNr
        red/red_wash SnacksDiffDeleteLineNr
        ink_strong/surface/bold SnacksDiffHeader
        amber/amber_wash/bold DiffText
        ink_strong/green_highlight/bold DiffTextAdd DiffviewDiffText
        ink_strong/review_added_word/bold DiffviewRightDiffText
        secondary/review_removed_word DiffviewLeftDiffText
        ink_strong/red_highlight/bold DiffviewReviewBeforeWord
        secondary/paper DiffviewReviewContext
        muted/paper DiffviewReviewGutter
        green/review_added DiffviewReviewAdded
        copper/review_removed DiffviewReviewRemoved
        ink/-/bold DiffviewReviewCurrentNumber DiffviewReviewAttention
        -/cursor_line DiffviewReviewCursor
        -/review_preview DiffviewReviewPreview
        -/blue_wash DiffviewReviewPreviewPeer
        disabled/- DiffviewReviewPreviewMuted
        muted/paper DiffviewReviewFold
        ink/surface/bold DiffviewReviewFocusedWinbar
        blue/blue_wash/bold,underline DiffviewReviewPaneActive
        blue/-/bold DiffviewReviewFocusBorder
        muted/surface DiffviewReviewPaneIdle
        teal/-/bold DiffviewReviewUnreadCount
        blue/-/bold DiffviewReviewOpenCount
        green/-/bold DiffviewReviewDoneCount
        green/-/bold DiffviewFilePanelInsertions
        red/-/bold DiffviewFilePanelDeletions
        blue/-/bold DiffviewFilePanelTitle
        blue/blue_wash/bold DiffviewReviewGithub
        secondary/surface DiffviewReviewCommentPreview DiffviewReviewWinbarFile
        border_strong/paper DiffviewReviewCommentBorder
        paper/blue/bold DiffviewReviewExplorerTitle DiffviewReviewDiffMode
        paper/teal/bold DiffviewReviewScrollMode
        blue/blue_wash/bold DiffviewReviewExplorerActive DiffviewReviewEditorTitle
        blue/-/bold DiffviewReviewExplorerFolder
        blue/paper DiffviewReviewEditorBorder
        ink/paper DiffviewReviewEditor
        teal/-/bold DiffviewReviewExplorerNote
        teal/teal_wash/bold DiffviewReviewPatchNote
        blue/-/bold DiffviewReviewPatchProgress
        ink/surface DiffviewReviewGuideCode
        blue/surface/bold DiffviewReviewPseudoKeyword
        green/surface DiffviewReviewPseudoString
        teal/surface/bold DiffviewReviewPseudoCall
        muted/surface/italic DiffviewReviewPseudoComment
        ink DiffviewReviewCodeText
        amber/-/bold DiffviewReviewPanelUnviewed
        secondary/-/bold DiffviewReviewStatusFile
        muted/surface DiffviewReviewWinbarUnviewed
        green/surface DiffviewReviewWinbarViewed
    """
    links = """
        FloatBorder SnacksPickerBorder WhichKeyBorder
        NormalFloat TroubleNormalFloat
        NormalFloat SnacksPicker WhichKeyNormal
        DiffAdd SnacksDiffAdd
        DiffDelete SnacksDiffDelete
        Changed SnacksPickerGitStatusModified
        PmenuSel OilCursorLine
        Title AerialGuide
        Comment WhichKeyDesc
        Title RenderMarkdownH1 RenderMarkdownH2 RenderMarkdownH3 RenderMarkdownH4 RenderMarkdownH5 RenderMarkdownH6
        NormalFloat RenderMarkdownCode RenderMarkdownCodeInline
    """
    lines = ['vim.o.background = "light"', 'vim.cmd("highlight clear")', 'vim.g.colors_name = "paper"', 'local hl = vim.api.nvim_set_hl']
    for name, spec in groups(highlights):
        fg, bg, style = (spec.split("/") + ["-", "-", "-"])[:3]
        attrs = [f'{key} = "{C[token]}"' for key, token in (("fg", fg), ("bg", bg)) if token != "-"]
        attrs.extend(f"{attr} = true" for attr in style.split(",") if attr != "-")
        lines.append(f'hl(0, "{name}", {{ {", ".join(attrs)} }})')
    for name, link in groups(links):
        lines.append(f'hl(0, "{name}", {{ link = "{link}" }})')
    return "\n".join(lines) + "\n"


def fish():
    styles = """
        ink fish_color_normal fish_color_param fish_color_end fish_pager_color_description
        blue fish_color_command fish_color_keyword fish_pager_color_prefix
        green fish_color_quote __fish_git_prompt_color_stagedstate
        orange fish_color_operator fish_color_redirection
        muted fish_color_comment fish_color_autosuggestion fish_pager_color_progress
        teal fish_color_escape fish_color_cwd fish_color_match fish_color_ssh __fish_git_prompt_color_branch __fish_git_prompt_color_upstream
        amber __fish_git_prompt_color_dirtystate
        teal/-/underline fish_color_valid_path
        red fish_color_error fish_color_cancel
        ink_strong/selection fish_color_selection fish_pager_color_selected_background
        ink_strong/amber_wash/bold,underline fish_color_search_match
        ink/surface fish_pager_color_background
    """
    output = []
    for name, spec in groups(styles):
        fg, bg, style = (spec.split("/") + ["-", "-", "-"])[:3]
        args = [C[fg][1:]]
        if bg != "-":
            args.append(f"--background={C[bg][1:]}")
        args.extend(f"--{attr}" for attr in style.split(",") if attr != "-")
        output.append(f"set -g {name} {' '.join(args)}")
    output.extend([
        'if test -r ~/.config/paper/fzf.opts; and read -l paper_fzf < ~/.config/paper/fzf.opts',
        '    if not string match -q -- "*$paper_fzf" "$FZF_DEFAULT_OPTS"',
        '        set -gx FZF_DEFAULT_OPTS (string trim -- "$FZF_DEFAULT_OPTS $paper_fzf")',
        '    end',
        'end',
    ])
    return "\n".join(output) + "\n"


def fzf():
    options = colors("""
        paper bg
        ink fg preview-fg
        selection bg+
        ink_strong fg+
        blue hl hl+
        orange prompt label
        green pointer
        border_strong border preview-border
        surface preview-bg
        muted info footer
    """)
    return "--color=light," + ",".join(f"{key}:{val}" for key, val in options.items()) + "\n"


def pi():
    return {
        "$schema": "https://pi.dev/schemas/theme.schema.json",
        "name": "paper",
        "appearance": "light",
        "colors": colors("""
            blue accent borderAccent mdHeading mdLink mdListBullet syntaxKeyword thinkingMedium
            border_strong border borderMuted mdCodeBlockBorder mdQuoteBorder mdHr thinkingMinimal
            green success toolDiffAdded syntaxString
            red error toolDiffRemoved
            amber warning mdCode syntaxNumber thinkingHigh
            muted muted thinkingText mdLinkUrl toolDiffContext syntaxComment
            disabled dim scrollbarThumb
            ink text userMessageText customMessageText toolTitle toolOutput mdCodeBlock syntaxVariable syntaxOperator
            selection selectedBg
            surface scrollbarTrack userMessageBg
            surface_alt customMessageBg
            amber_wash searchMatchBg toolPendingBg
            ink_strong searchMatchText
            teal customMessageLabel mdQuote syntaxFunction bashMode thinkingLow
            green_wash toolSuccessBg
            red_wash toolErrorBg
            orange syntaxType thinkingXhigh
            secondary syntaxPunctuation
            border thinkingOff
            red thinkingMax
        """),
        "export": colors("paper pageBg\nsurface cardBg\namber_wash infoBg"),
    }


def git():
    return f"""[delta]
    plus-style = "syntax {C['green_wash']}"
    plus-emph-style = "syntax {C['green_highlight']}"
    minus-style = "syntax {C['red_wash']}"
    minus-emph-style = "syntax {C['red_highlight']}"
    zero-style = "syntax {C['paper']}"
    line-numbers-left-style = "{C['muted']}"
    line-numbers-right-style = "{C['muted']}"
    line-numbers-minus-style = "{C['red']}"
    line-numbers-plus-style = "{C['green']}"
    line-numbers-zero-style = "{C['muted']}"
    hunk-header-style = "line-number {C['muted']}"
    hunk-header-file-style = "{C['muted']}"
    hunk-header-line-number-style = "{C['muted']}"
    inline-hint-style = "{C['muted']}"
    hunk-header-decoration-style = "{C['border_strong']} box"
    file-style = "{C['ink_strong']} bold"
    file-decoration-style = "{C['border_strong']} box"
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="report stale or missing outputs")
    args = parser.parse_args()
    if len(C) != 36 or len(set(C.values())) != len(C) or not all(re.fullmatch("#[0-9a-f]{6}", value) for value in C.values()):
        parser.error("expected 36 distinct RGB colors")
    if len(ANSI) != 16:
        parser.error("expected 16 ANSI slots")
    try:
        outputs = {
            PORTS / "kitty.conf": kitty(),
            PORTS / "tmux.conf": tmux(),
            PORTS / "nvim/colors/paper.lua": nvim(),
            PORTS / "fish.fish": fish(),
            PORTS / "fzf.opts": fzf(),
            PORTS / "git.config": git(),
            PORTS / "colors.json": json.dumps(C, indent=2) + "\n",
            PORTS / "review-tui.json": json.dumps({
                role: C[color] for role, color in {
                    "background": "paper", "panel": "surface", "text": "ink",
                    "group_background": "surface_alt",
                    "muted": "secondary", "accent": "teal", "border": "border_strong",
                    "viewed": "green", "error": "red",
                    "heading": "blue", "code": "orange", "code_background": "surface_alt",
                    "state_open": "surface_alt", "state_done": "green_wash",
                    "state_unread": "teal_wash", "state_replying": "blue_wash",
                    "state_pending": "amber_wash", "state_attention": "red_wash",
                    "severity_low": "amber", "severity_info": "muted",
                }.items()
            } | DATA["review_tui"], indent=2) + "\n",
            ROOT.parent / "pi/.pi/agent/themes/paper.json": json.dumps(pi(), indent=2) + "\n",
        }
    except KeyError as error:
        parser.error(f"unknown color: {error}")
    stale = False
    for path, output in outputs.items():
        if args.check:
            if not path.is_file() or path.read_text() != output:
                print(f"Stale: {path.relative_to(ROOT.parent)}")
                stale = True
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(output)
    return int(stale)


if __name__ == "__main__":
    raise SystemExit(main())
