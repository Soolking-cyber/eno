#!/bin/sh
# A stand-in for ffmpeg. The first line of the input says what the encode does:
#   [slow] exit N | kill | sleep N | none | mp4 SIZE [what the probe of the output prints]
export LC_ALL=C
in=; prev=
for last; do [ "$prev" = -i ] && in=$last; prev=$last; done
case " $* " in
*" -c:v "*) ;;
*)
  sed -n 's/^SAYS //p' "$last" | tr '|' '\n' >&2
  exit 1
  ;;
esac
IFS=' ' read -r what size says <"$in"
if [ "$what" = slow ]; then
  sleep 1
  IFS=' ' read -r _ what size says <"$in"
fi
case $what in
exit) exit "$size" ;;
kill) kill -9 $$ ;;
sleep) exec sleep "$size" ;;
none) exit 0 ;;
mp4) box=ftyp ;;
*) box=free ;;
esac
{
  printf 'xxxx%sisom\nSAYS %s\n' "$box" "$says"
  printf '%*s' "$size" ''
} | head -c "$size" >"$last"
