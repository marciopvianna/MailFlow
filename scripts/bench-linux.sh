#!/usr/bin/env bash
# Benchmark de memória do MailFlow no Linux (Fase 0).
#
# ESTADO: escrito, mas AINDA NÃO EXECUTADO. Não há distribuição Linux disponível no
# ambiente onde a Fase 0 foi validada. Nenhum número de Linux foi publicado.
#
# Mede a soma de PSS (Proportional Set Size) de toda a árvore de processos do app
# (mailflow-desktop + WebKitWebProcess/WebKitNetworkProcess filhos) via
# /proc/<pid>/smaps_rollup. Usa o mesmo roteiro de marcas do Windows (MAILFLOW_BENCH=1).
#
# Uso: scripts/bench-linux.sh [cenário: empty|small|standard|large] [execuções]
set -euo pipefail

SCENARIO="${1:-standard}"
RUNS="${2:-3}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
EXE="${EXE:-$ROOT/target/release/mailflow-desktop}"
OUT="$ROOT/benchmarks/results"
mkdir -p "$OUT"
STAMP="$(date +%Y%m%d-%H%M%S)"
SUMMARY="$OUT/linux-$STAMP-summary.csv"

case "$SCENARIO" in
  empty)    export MAILFLOW_NO_SEED=1; ACC=3; MSG=0 ;;
  small)    ACC=1; MSG=1000 ;;
  standard) ACC=3; MSG=50000 ;;
  large)    ACC=3; MSG=100000 ;;
  *) echo "cenário desconhecido: $SCENARIO" >&2; exit 2 ;;
esac

DATA="${XDG_DATA_HOME:-$HOME/.local/share}/mailflow-dev/bench/$SCENARIO"
rm -rf "$DATA"; mkdir -p "$DATA"
export MAILFLOW_DATA_DIR="$DATA" MAILFLOW_BENCH=1 MAILFLOW_SEED_ACCOUNTS="$ACC" MAILFLOW_SEED_MESSAGES="$MSG"

tree_pids() {
  local root="$1" pids="$1" grew=1
  while [ "$grew" = 1 ]; do
    grew=0
    for p in $(ps -o pid= --ppid "$(echo "$pids" | tr ' ' ',')" 2>/dev/null); do
      case " $pids " in *" $p "*) ;; *) pids="$pids $p"; grew=1 ;; esac
    done
  done
  echo "$pids"
}

pss_kb() {
  local total=0
  for p in $1; do
    v=$(awk '/^Pss:/ {print $2}' "/proc/$p/smaps_rollup" 2>/dev/null || echo 0)
    total=$((total + ${v:-0}))
  done
  echo "$total"
}

mark_unix() { awk -F'\t' -v l="$1" '$1==l {print $3}' "$DATA/bench-marks.log" 2>/dev/null; }

run_once() {
  rm -f "$DATA/bench-marks.log"
  "$EXE" & local pid=$!
  local peak=0 idle=() start; start=$(date +%s%3N)
  while kill -0 "$pid" 2>/dev/null; do
    local kb; kb=$(pss_kb "$(tree_pids "$pid")")
    [ "$kb" -gt "$peak" ] && peak=$kb
    local is; is=$(mark_unix idle_start)
    if [ -n "$is" ] && [ "$(date +%s%3N)" -gt $((is + 10000)) ]; then idle+=("$kb"); fi
    [ -n "$(mark_unix done)" ] && break
    [ $(( $(date +%s%3N) - start )) -gt 180000 ] && { echo "tempo esgotado" >&2; break; }
    sleep 0.5
  done
  kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true
  local med; med=$(printf '%s\n' "${idle[@]:-0}" | sort -n | awk '{a[NR]=$1} END {print a[int((NR+1)/2)]}')
  local ui; ui=$(awk -F'\t' '$1=="ui_ready" {print $2}' "$DATA/bench-marks.log")
  echo "$SCENARIO,$1,$ui,$((peak / 1024)),$((med / 1024))" >> "$SUMMARY"
}

echo "scenario,run,startup_ms,peak_pss_mb,idle_median_pss_mb" > "$SUMMARY"
echo "[$SCENARIO] preparo (gera dados, não medido)"; run_once 0; sed -i '$d' "$SUMMARY"
for r in $(seq 1 "$RUNS"); do echo "[$SCENARIO] execução $r"; run_once "$r"; done
column -s, -t "$SUMMARY"
echo "Ambiente: $(uname -sr); $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2); $(free -g | awk '/Mem:/ {print $2}') GB"
