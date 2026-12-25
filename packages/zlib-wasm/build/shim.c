// SPDX-License-Identifier: Zlib
// What index.ts calls of zlib: one stream at a time, fed from `in` and written to `out`, two fixed buffers. The state is
// deflateInit's own (window 15 bits, memory level 8, the default strategy), as compress2's is, which qCompress calls
// (OpenShoresMain@063e763 src/lib/data/designs/aubpv2.cpp:133). deflate gives the same bytes however the input and the
// output are cut up at the levels used here, 1 to 9 (at level 0 it does not, so index.ts refuses it).
#include "zlib.h"

#define IN_SIZE (1 << 18)
#define OUT_SIZE (1 << 16)

static unsigned char in[IN_SIZE];
static unsigned char out[OUT_SIZE];
static z_stream s;
static int open;

unsigned char *zw_in(void) { return in; }
unsigned char *zw_out(void) { return out; }
int zw_in_size(void) { return IN_SIZE; }
int zw_out_size(void) { return OUT_SIZE; }

/* Starts a stream at `level`, dropping one left open; zlib's code: 0 is Z_OK. */
int zw_start(int level) {
  if (open) deflateEnd(&s);
  open = 0;
  s.zalloc = Z_NULL;
  s.zfree = Z_NULL;
  s.opaque = Z_NULL;
  int code = deflateInit(&s, level);
  open = code == Z_OK;
  return code;
}

/* The next `n` bytes, which are at the start of `in`. */
void zw_give(unsigned n) {
  s.next_in = in;
  s.avail_in = n;
}

/* Compresses what was given until `out` is full or it is used up (`last`: until the stream has ended). How many bytes
   are in `out`: fewer than its size when done. Below 0, zlib's error. */
int zw_run(int last) {
  s.next_out = out;
  s.avail_out = OUT_SIZE;
  int code = deflate(&s, last ? Z_FINISH : Z_NO_FLUSH);
  /* Z_BUF_ERROR: nothing was left to do, or `out` is full; neither is a failure. */
  if (code < 0 && code != Z_BUF_ERROR) return code;
  int made = OUT_SIZE - (int)s.avail_out;
  if (last && made < OUT_SIZE && code != Z_STREAM_END) return Z_STREAM_ERROR;
  return made;
}

/* Frees the stream's state. */
void zw_end(void) {
  if (open) deflateEnd(&s);
  open = 0;
}
