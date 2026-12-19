# Determinism fixtures

All clips are 16 kHz mono s16le WAV, cut or generated with ffmpeg on 2026-12-18 (commands in the ticket log below). SHA-256 prefix in brackets.

| Clip | Length | Content | Source | Licence |
|---|---|---|---|---|
| `en_clean.wav` [59dfb9a4acb36fe2] | 11 s | Clean English speech (JFK inaugural address excerpt) | `samples/jfk.wav` in whisper.cpp v1.9.6 (MIT repo) | US federal government work: public domain (inference; the repo does not state the clip's licence) |
| `en_noisy.wav` [b6f2d347bf44e506] | 11 s | `en_clean` + pink noise, amplitude 0.15, seed 42 (`anoisesrc` + `amix normalize=0`) | derived | as above |
| `it_30s.wav` [951e97c41299afe7] | 30 s | Italian verse read aloud, from 0:30 | LibriVox, *Favole di Jean de La Fontaine, libro 11*, `favole_01_libro11_lafontaine_64kb.mp3` (archive.org `favole_di_la_fontaine_11_pf_librivox`) | Public domain (CC PD) |
| `de_30s.wav` [9dd1d0e759d56ce2] | 30 s | German prose, from 0:30 | LibriVox, *Die Insel der Pinguine*, `inselderpinguine_01_france_64kb.mp3` (archive.org `dieinselderpinguine_2608_librivox`) | Public Domain Mark 1.0 |
| `es_30s.wav` [572d9b1246c890e3] | 30 s | Spanish prose, from 0:30 | LibriVox, *Cuentos de la selva*, `cuentosdelaselva_03_quiroga_64kb.mp3` (archive.org `cuentosdelaselva_1603_librivox`) | Public Domain Mark 1.0 |
| `en_long_3m.wav` [30c33b16eb8a3a6e] | 180 s | English prose, long-form (crosses six 30 s windows), from 0:30 | LibriVox, *The Schoolmaster and Other Stories* (Chekhov), `schoolmasterandotherstories_03_chekhov_64kb.mp3` (archive.org `the_schoolmaster_1304_librivox`) | CC0 1.0 |
| `silence_20s.wav` [5b681282934c9f51] | 20 s | Digital silence (`anullsrc`) | generated | CC0 (no creative content) |
| `music_20s.wav` [6e444aba43984e25] | 20 s | Synthetic stepped two-tone chord + AM 880 Hz tone (`aevalsrc`) | generated | CC0 (no creative content) |

## Commands

```sh
F="-ar 16000 -ac 1 -c:a pcm_s16le"
cp whisper.cpp/samples/jfk.wav fixtures/en_clean.wav
ffmpeg -i whisper.cpp/samples/jfk.wav -f lavfi -i "anoisesrc=color=pink:amplitude=0.15:seed=42:sample_rate=16000:duration=11" \
  -filter_complex "[0:a][1:a]amix=inputs=2:duration=first:normalize=0" $F fixtures/en_noisy.wav
ffmpeg -ss 30 -t 30  -i src/it.mp3 $F fixtures/it_30s.wav        # likewise de, es
ffmpeg -ss 30 -t 180 -i src/en_long.mp3 $F fixtures/en_long_3m.wav
ffmpeg -f lavfi -i "anullsrc=r=16000:cl=mono" -t 20 $F fixtures/silence_20s.wav
ffmpeg -f lavfi -i "aevalsrc='0.2*sin(2*PI*(220+110*floor(t/2))*t)+0.1*sin(2*PI*(330+165*floor(t/2))*t)+0.05*sin(2*PI*2*t)*sin(2*PI*880*t)':s=16000:d=20" $F fixtures/music_20s.wav
```

## Models

From `huggingface.co/ggerganov/whisper.cpp` at commit `5359861c739e955e79d9a303bcbc70fb988958b1`, each verified against HF's LFS SHA-256: `ggml-tiny.bin` (be07e048…), `ggml-tiny-q5_1.bin` (81871056…), `ggml-base.bin` (60ed5bc3…), `ggml-base-q5_1.bin` (422f1ae4…). Multilingual models, so language detection is exercised. MIT.
