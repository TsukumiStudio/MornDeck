# 補完のプレビュー: 打っている途中に、Tab で出るのと同じ候補をカーソルの後ろと下の行に薄く出す。→ か Tab で確定する。
# 候補は zsh の補完を裏のプロセスで動かして集めるので、打つ手は止まらない
() {
  emulate -L zsh
  autoload -Uz is-at-least
  is-at-least 5.3 || return 1
  # 同じことをするプラグインを入れている人には出さない
  (( ! $+functions[_zsh_autosuggest_start] )) || return 1
  zmodload zsh/zle zsh/zpty zsh/system zsh/parameter 2>/dev/null || return 1
  autoload -Uz add-zle-hook-widget 2>/dev/null || return 1
} || return 0

# 補完を使う設定が無い人にも Tab 補完を効かせる (-i: 持ち主の怪しいフォルダは聞かずに外す)
(( $+functions[compdef] )) || { autoload -Uz compinit && compinit -i }
# 大文字と小文字の違いで黙って失敗しないようにする (自分で決めている人はそのまま)
() {
  local -a found
  zstyle -g found ':completion:*' matcher-list || zstyle ':completion:*' matcher-list '' 'm:{a-zA-Z}={A-Za-z}'
}

# _for: 候補を頼んだときの行、_head: 行のうち今の語より前、_best: 今の語を置き換える候補、_list: 下の行に出す候補
typeset -g _mdeck_pv_for= _mdeck_pv_head= _mdeck_pv_best= _mdeck_pv_list=
# 付けた色は印で見分ける。zsh は打鍵に合わせて範囲の数字をずらすので、範囲では見つけられない (5.8 までは印が残らず、色で見分ける)
typeset -g _mdeck_pv_color='fg=8'
is-at-least 5.9 && _mdeck_pv_color+=' memo=mdeck'
typeset -gi _mdeck_pv_fd=0 _mdeck_pv_pid=0

# ---- 裏のプロセス: 候補を集める ----

# 補完の関数が候補を足す compadd の代わり。足される候補を控える
_mdeck_pv_compadd() {
  # 候補を足さずにふるうだけの呼び出し
  if [[ "${(j: :)@[1,(i)(-|--)]}" == *-(O|A|D)\ * ]]; then
    builtin compadd "$@"
    return
  fi
  local -A o
  local -a hits flags
  zparseopts -E -A o -a flags - a k q Q f e n U l 1 2 C F: P: S: p: s: i: I: W: d: J: X: x: V: r: R: E: M+: o:
  builtin compadd -A hits "$@"
  builtin compadd "$@"
  local -i ret=$?
  local h full dir typed="$IPREFIX$PREFIX" lead="$IPREFIX${o[-P]}${o[-p]}"
  for h in $hits; do
    (( $#_mdeck_pv_hits < 300 )) || break
    dir=
    [[ -n ${o[(I)-f]} && -d "${o[-W]:-${(Q)${o[-p]}/#\~/$HOME}}$h" ]] && dir=/
    [[ -n ${o[(I)-Q]} ]] || h=${(q)h}
    h+="${o[-s]}$dir"
    full="$lead$h"
    [[ ${(L)full[1,$#typed]} == ${(L)typed} ]] || continue
    _mdeck_pv_typed=$typed
    _mdeck_pv_hits+=("$full")
    _mdeck_pv_show+=("$h")
  done
  return ret
}

_mdeck_pv_collect() {
  typeset -ga _mdeck_pv_hits _mdeck_pv_show
  typeset -g _mdeck_pv_typed=
  unset 'compstate[vared]'
  # 引用符の中は、閉じ方まで合わせられないので出さない
  [[ -n $QIPREFIX ]] || _main_complete
  print -rn -- $'\1'"$_mdeck_pv_typed"$'\3'"${(pj:\2:)_mdeck_pv_hits}"$'\3'"${(pj:\2:)_mdeck_pv_show}"$'\4'
  kill -KILL $sysparams[pid]
}

_mdeck_pv_child() {
  functions[compadd]=$functions[_mdeck_pv_compadd]
  zle -C _mdeck_pv_collect complete-word _mdeck_pv_collect
  bindkey '^I' _mdeck_pv_collect
  vared 1
}

_mdeck_pv_worker() {
  local out
  print -r -- $sysparams[pid]
  zpty mdeck_pv _mdeck_pv_child ${(q)1}
  zpty -w -n mdeck_pv $'\t'
  zpty -r mdeck_pv out $'*\4'
  zpty -d mdeck_pv
  print -rn -- "${${out##*$'\1'}%$'\4'}"
}

# ---- 打っているシェル: 頼む・出す・確定する ----

_mdeck_pv_cancel() {
  (( _mdeck_pv_fd )) || return 0
  zle -F $_mdeck_pv_fd
  exec {_mdeck_pv_fd}<&-
  (( _mdeck_pv_pid )) && kill -TERM $_mdeck_pv_pid 2>/dev/null
  _mdeck_pv_fd=0 _mdeck_pv_pid=0
}

_mdeck_pv_clear() {
  region_highlight=("${(@)region_highlight:#* $_mdeck_pv_color}")
  _mdeck_pv_best= _mdeck_pv_list= POSTDISPLAY=
}

# 今の語が候補の頭に当たる間だけ、残りと一覧を薄く出す
_mdeck_pv_show() {
  local word="${LBUFFER#$_mdeck_pv_head}" ghost=
  region_highlight=("${(@)region_highlight:#* $_mdeck_pv_color}")
  POSTDISPLAY=
  [[ ${(L)_mdeck_pv_best[1,$#word]} == ${(L)word} ]] && ghost="${_mdeck_pv_best[$#word+1,-1]}"
  POSTDISPLAY=$ghost
  [[ -n $_mdeck_pv_list ]] && POSTDISPLAY+=$'\n'$_mdeck_pv_list
  [[ -n $POSTDISPLAY ]] || return 0
  region_highlight+=("$#BUFFER $(( $#BUFFER + $#POSTDISPLAY )) $_mdeck_pv_color")
}

# 描き直すたびに呼ばれる。行が変わったときだけ候補を頼み直す
_mdeck_pv_update() {
  emulate -L zsh
  if [[ $BUFFER$'\0'$CURSOR == "$_mdeck_pv_for" ]]; then
    # Tab で zsh の一覧が出たら、同じものを重ねて出さない
    [[ $LASTWIDGET == *complete* ]] && _mdeck_pv_clear
    return
  fi
  _mdeck_pv_for=$BUFFER$'\0'$CURSOR
  _mdeck_pv_cancel
  if [[ $CONTEXT != start || -z ${BUFFER// } || $CURSOR -ne $#BUFFER || $BUFFER == *$'\n'* || $#BUFFER -gt 500 ]]; then
    _mdeck_pv_clear
    return
  fi
  # 答えが来るまで、前の候補が今の語に合う間は残す (打つたびにちらつかせない)
  local word="${LBUFFER#$_mdeck_pv_head}"
  if [[ -n $_mdeck_pv_best && $LBUFFER == "$_mdeck_pv_head"* && ${(L)_mdeck_pv_best[1,$#word]} == ${(L)word} ]]; then
    _mdeck_pv_show
  else
    _mdeck_pv_clear
  fi
  # 貼り付けや打ち続けている間は、手が止まってから頼む
  (( PENDING || KEYS_QUEUED_COUNT )) && { _mdeck_pv_for=; return }
  exec {_mdeck_pv_fd}< <(_mdeck_pv_worker "$BUFFER" 2>/dev/null)
  read -r -u $_mdeck_pv_fd _mdeck_pv_pid
  zle -F -w $_mdeck_pv_fd _mdeck_pv_receive
}

_mdeck_pv_receive() {
  emulate -L zsh
  setopt extendedglob
  local out typed item
  local -a parts hits show
  IFS= read -r -d '' -u $1 out
  _mdeck_pv_cancel
  parts=("${(@ps:\3:)out}")
  typed=$parts[1]
  hits=("${(@ps:\2:)parts[2]}") show=("${(@ps:\2:)parts[3]}")
  hits=("${(@)hits%% #}") show=("${(@u)show%% #}")
  show=(${show:#})
  if [[ -z $hits[1] || $LBUFFER != *"$typed" ]]; then
    _mdeck_pv_clear
    zle -R
    return
  fi
  _mdeck_pv_head="${LBUFFER[1,$#LBUFFER-$#typed]}"
  # 打った字と大文字小文字まで同じものを先に。もう打ち終わった語には出さない
  _mdeck_pv_best=${${(M)hits:#${(b)typed}*}[1]:-$hits[1]}
  (( $hits[(Ie)$typed] )) && _mdeck_pv_best=
  # まだ 1 字も打っていない語は、候補が 1 つのときだけ後ろに出す (一覧は出す)
  [[ -z $typed ]] && (( $#show > 1 )) && _mdeck_pv_best=
  # 一覧は 1 行に入る分だけ
  _mdeck_pv_list=
  if (( $#show > 1 )); then
    local -i n=0 room=$(( COLUMNS - 8 ))
    for item in $show; do
      item=${(V)item}
      (( ${(m)#_mdeck_pv_list} + ${(m)#item} + 2 > room )) && break
      _mdeck_pv_list+="${_mdeck_pv_list:+  }$item"
      (( ++n ))
    done
    (( n && n < $#show )) && _mdeck_pv_list+="  +$(( $#show - n ))"
  fi
  _mdeck_pv_show
  zle -R
}

_mdeck_pv_finish() {
  _mdeck_pv_cancel
  _mdeck_pv_clear
  _mdeck_pv_for=
  zle -R
}

# カーソルの後ろに続きの文字が出ていれば確定する。下の行の一覧だけなら何もしない (偽を返す)
_mdeck_pv_take() {
  local word="${LBUFFER#$_mdeck_pv_head}"
  [[ $CURSOR -eq $#BUFFER && $LBUFFER == "$_mdeck_pv_head"* ]] || return 1
  (( $#_mdeck_pv_best > $#word )) && [[ ${(L)_mdeck_pv_best[1,$#word]} == ${(L)word} ]] || return 1
  LBUFFER="$_mdeck_pv_head$_mdeck_pv_best"
  _mdeck_pv_clear
}

# →: 確定するものが無ければ元の動き
_mdeck_pv_accept() {
  _mdeck_pv_take || zle $_mdeck_pv_right
}

# Tab: 確定するものが無ければ元の動き (zsh の補完や、利用者が割り当てたもの)
_mdeck_pv_tab() {
  _mdeck_pv_take && return
  zle $_mdeck_pv_tab_orig
  # 次の字を打つまで出さない。出すと、Tab の連打で候補を順に入れている途中の Tab が確定になる
  _mdeck_pv_cancel
  _mdeck_pv_clear
  _mdeck_pv_for=$BUFFER$'\0'$CURSOR
}

zle -N _mdeck_pv_receive
zle -N _mdeck_pv_accept
add-zle-hook-widget line-pre-redraw _mdeck_pv_update
add-zle-hook-widget line-finish _mdeck_pv_finish
typeset -g _mdeck_pv_right=${"$(bindkey '^[[C')"##* }
[[ $_mdeck_pv_right == undefined-key ]] && _mdeck_pv_right=forward-char
bindkey '^[[C' _mdeck_pv_accept
bindkey '^[OC' _mdeck_pv_accept
# 文字列を割り当てている人 (bindkey -s) の Tab はそのままにする
typeset -g _mdeck_pv_tab_orig=${"$(bindkey '^I')"##* }
[[ $_mdeck_pv_tab_orig == *\" ]] || { zle -N _mdeck_pv_tab; bindkey '^I' _mdeck_pv_tab }
