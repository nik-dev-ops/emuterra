# The `htop` capture

`htop-120x40.bin` is output of `htop 3.4.1` on a 120×40 terminal: the first two
frames and a `CSI 4 T` (scroll down) sequence at offset 106 585. It is the input of
`crates/emuterra-termcore/tests/htop_capture.rs`.

Process names and paths were replaced with neutral ones of the same length, so
every escape sequence keeps its offset. The file is `binary` in `.gitattributes`
because line-ending conversion would change what it tests.

To capture a new one:

```sh
script -q -c "stty rows 40 cols 120; htop -d 5" htop.out
```
