typeset -gA ZSH_HIGHLIGHT_STYLES

# Command types, including commands already cached by Zsh.
ZSH_HIGHLIGHT_STYLES+=(arg0 'fg=#{{ primary.hex }},bold'
    command 'fg=#{{ primary.hex }},bold' hashed-command 'fg=#{{ primary.hex }},bold'
    builtin 'fg=#{{ primary.hex }},bold' alias 'fg=#{{ primary.hex }},bold'
    function 'fg=#{{ primary.hex }},bold' precommand 'fg=#{{ primary.hex }},bold'
    global-alias 'fg=#{{ secondary.hex }}' suffix-alias 'fg=#{{ primary.hex }},underline'
    unknown-token 'fg=#{{ error.hex }},bold' reserved-word 'fg=#{{ tertiary.hex }}'
    default 'fg=#{{ onSurface.hex }}'
    path 'fg=#{{ secondary.hex }},underline' path_prefix 'fg=#{{ secondary.hex }},underline'
    autodirectory 'fg=#{{ secondary.hex }},underline'
    single-hyphen-option 'fg=#{{ tertiary.hex }}' double-hyphen-option 'fg=#{{ tertiary.hex }}'
    single-quoted-argument 'fg=#{{ secondary.hex }}' double-quoted-argument 'fg=#{{ secondary.hex }}'
    dollar-quoted-argument 'fg=#{{ secondary.hex }}' dollar-double-quoted-argument 'fg=#{{ primary.hex }}'
    globbing 'fg=#{{ tertiary.hex }}' history-expansion 'fg=#{{ tertiary.hex }}'
    commandseparator 'fg=#{{ terminalMuted.hex }}' redirection 'fg=#{{ tertiary.hex }}'
    command-substitution-delimiter 'fg=#{{ tertiary.hex }}'
    process-substitution-delimiter 'fg=#{{ tertiary.hex }}' comment 'fg=#{{ terminalMuted.hex }}')
typeset -g ZSH_AUTOSUGGEST_HIGHLIGHT_STYLE='fg=#{{ terminalMuted.hex }}'
