#!/usr/bin/env bash
# Measures how fast live-transcribe is on 30 s of synthetic speech.
#
#   bash scripts/measure-live-speed.sh [work-dir]
#
# Prints the time split of every Near-Live Window beside the finite workflow
# on the same clip, then the whole live-transcribe run with its final text.
# The machine load is printed with each part: repeat a run taken under load.
#
# THREADS (default 4) pins the measured processes to that many cores and sets
# the size of the thread pool. MODEL (default tiny.en) must be in the Hugging
# Face cache. Needs FFmpeg with libflite, jq and taskset.
set -euo pipefail

root="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
work="${1:-${TMPDIR:-/tmp}/native-whisperx-live-speed}"
threads="${THREADS:-4}"
model="${MODEL:-tiny.en}"
cores="0-$((threads - 1))"
target="${CARGO_TARGET_DIR:-$root/target}"

mkdir -p "$work"
if [[ ! -f "$work/clip.wav" ]]; then
  cat >"$work/speech.txt" <<'TEXT'
The old lighthouse keeper climbed the winding stairs every evening before the sun went down, and he checked the great lamp carefully because the ships that passed the rocky coast depended on its steady light during the long winter storms. He stayed awake through the night, listening to the wind and the waves, and writing short notes in a worn leather book about the weather, the tides and the vessels he had seen. When spring finally returned, the fishermen from the village brought him fresh bread and told him stories about the harbor, the market, and the children who were learning to sail small boats along the quiet shore. Nobody in the village could remember a time before the lighthouse, and nobody wanted to imagine the coast without it.
TEXT
  ffmpeg -hide_banner -loglevel error -f lavfi \
    -i "flite=textfile='$work/speech.txt':voice=slt" -t 30 -ar 16000 -ac 1 "$work/clip.wav"
fi
ffmpeg -hide_banner -loglevel error -y -i "$work/clip.wav" -f f32le "$work/clip.f32le"

cd "$root"
echo "== time split per window (threads: $threads, cores: $cores) =="
NATIVE_WHISPERX_LIVE_SPEED_PCM="$work/clip.f32le" NATIVE_WHISPERX_LIVE_SPEED_MODEL="$model" \
  RAYON_NUM_THREADS="$threads" \
  cargo test --release --locked -p native-whisperx --lib \
  --config "target.'cfg(all())'.runner = ['taskset', '-c', '$cores']" \
  live_windows_load_the_model_once_and_decode_each_window_once -- --ignored --nocapture

echo "== whole live-transcribe run =="
cargo build --release --locked -p native-whisperx-cli
echo "load before: $(cat /proc/loadavg)"
started="$(date +%s.%N)"
RAYON_NUM_THREADS="$threads" taskset -c "$cores" "$target/release/native-whisperx" \
  live-transcribe --model "$model" --model-cache-only "$work/clip.wav" \
  >"$work/live.jsonl" 2>"$work/live.stderr"
finished="$(date +%s.%N)"
echo "load after: $(cat /proc/loadavg)"
jq -rs --arg started "$started" --arg finished "$finished" '
  (map(select(.event == "sessionEnded"))[0]) as $end
  | "whole run: \((($finished | tonumber) - ($started | tonumber)) * 100 | round / 100) s for \($end.processedAudioSeconds) s of audio, \($end.finalSegmentCount) finals",
    "final text: \(map(select(.event == "final").text) | join(" "))"
' "$work/live.jsonl"
