// C interface to the Staveflow engine (implemented in ios/core/src/lib.rs).
//
// Threads
//   SFApp     main thread only.
//   SFRender  one audio thread at a time; never waits for the other handles.
//   SFMidi    any thread.
//   sf_voice_load and sf_voice_free may be called on any thread.
// The three are independent: they may be freed in any order, once nobody uses them.
//
// Memory
//   char * results belong to the caller: release them with sf_string_free.
//   Pointers inside structs are borrowed from the handle; each function says for how long.
//
// Every function accepts NULL handles (it then does nothing), and a failure inside the
// engine never unwinds into the caller.
//
// Times called "host" are seconds on the mach_absolute_time clock (CACurrentMediaTime()).

#ifndef STAVEFLOW_CORE_H
#define STAVEFLOW_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SFApp SFApp;
typedef struct SFRender SFRender;
typedef struct SFMidi SFMidi;
typedef struct SFVoice SFVoice;

// ---- Geometry ----
// Distances are in staff spaces; y = 0 is the top line of the upper staff, growing downwards.

enum {
    SF_GLYPH = 0, // a: x, y (baseline), scale
    SF_LINE = 1,  // a: x0, y0, x1, y1, thickness (either vertical or horizontal)
    SF_BEAM = 2,  // a: left x, y, right x, y, thickness (extends down from y)
    SF_TIE = 3,   // a: x0, x1, left y, height of the control points (negative curves up),
                  //    how much lower the right end is
    SF_KIND_MASK = 3,
    SF_TINTED = 4,     // changes colour with playback, see start/end
    SF_LEFT_HAND = 8,  // otherwise right hand
    SF_FAINT = 16,     // drawn in the staff colour
};

typedef struct {
    float x0, x1;     // horizontal extent, for culling
    float a[5];       // see the kinds above
    uint32_t glyph;   // Unicode code point in Bravura, below U+0100 in Edwin Italic
    float start, end; // ticks during which it sounds
    uint32_t flags;
    uint32_t pad;
} SFPrim;

// A note in the waterfall. Seconds from the start of the piece (or, for free play, seconds
// before now). Sorted: white keys first, then black; by start within each.
typedef struct {
    float x, width; // in keyboard units, see sf_key_span
    float start, end;
    float room; // start of the next note on the same key, INFINITY if there is none
    uint32_t left_hand, black, midi;
} SFBlock;

typedef struct {
    const SFPrim *prims; // sorted by x0
    size_t prim_count;
    float max_width; // widest prim: x1 - x0
    float bass_y;    // top line of the lower staff
    float top, bottom;
    const SFBlock *blocks;
    size_t block_count, white_count;
    float max_seconds; // longest block
    const double *bars; // start of every measure in seconds, then the end of the piece
    size_t bar_count;
    uint8_t low_key, high_key; // range used by the piece
} SFGeometry;

// The keyboard is SF_KEYBOARD_UNITS wide; keys are MIDI notes 21...108.
enum { SF_KEYBOARD_UNITS = 312, SF_WHITE_KEYS = 52 };
bool sf_key_span(uint8_t midi, float *x, float *width, bool *black);

// ---- App ----

// `home` holds the scores, the sounds and the settings; it is created when needed.
// On failure returns NULL and, if `error` is not NULL, sets it to a message.
SFApp *sf_app_new(const char *home, uint32_t sample_rate, SFRender **render, SFMidi **midi,
                  char **error);
void sf_app_free(SFApp *app);
void sf_render_free(SFRender *render);
void sf_midi_free(SFMidi *midi);
void sf_string_free(char *s);

// Language of the messages made by the engine: 0 English, 1 Chinese.
// Loading returns -1 if nothing was saved yet.
int32_t sf_language_load(const char *home);
void sf_language_set(bool chinese);
bool sf_language_save(const char *home);

// Bravura, for the glyph atlas. Static data.
const uint8_t *sf_font_data(size_t *length);
// Edwin Italic, for the glyphs below U+0100: words such as cresc.
const uint8_t *sf_text_font_data(size_t *length);
// Edwin Bold, for the glyphs from U+F000 to U+F0FF: headings such as Lento. Take away 0xF000.
const uint8_t *sf_bold_font_data(size_t *length);

// ---- Library ----

typedef struct {
    const char *title, *composer; // valid until the library changes
    uint8_t level;                // 1...5, 0 if unknown
    bool imported;
    double seconds;
    int32_t folder; // index, or -1
} SFItem;

size_t sf_library_count(const SFApp *app);
bool sf_library_item(SFApp *app, size_t index, SFItem *out);
// Returns the index, or -1 and a message. `is_new` is false if the file was already there.
int64_t sf_library_import(SFApp *app, const char *path, bool *is_new, char **error);
// A built-in piece is only hidden, see sf_library_restore.
bool sf_library_remove(SFApp *app, size_t index, char **error);
// Changes what the library shows; the file stays as it is. An empty title brings back the one
// in the file, level 0 means none. `folder` is a name (made if there is none like it), or NULL.
bool sf_library_edit(SFApp *app, size_t index, const char *title, const char *composer,
                     uint8_t level, const char *folder, char **error);
// Whether every word of `query` occurs in the title, the composer or the name of the folder.
bool sf_library_matches(const SFApp *app, size_t index, const char *query);
// Number of built-in pieces that were removed, and how to get them back.
size_t sf_library_hidden(const SFApp *app);
bool sf_library_restore(SFApp *app, char **error);

// Folders are sorted by name. Adding and renaming return the new index, or -1 and a message.
size_t sf_folder_count(const SFApp *app);
const char *sf_folder_name(const SFApp *app, size_t index); // valid until the library changes
int64_t sf_folder_add(SFApp *app, const char *name, char **error);
int64_t sf_folder_rename(SFApp *app, size_t index, const char *name, char **error);
// Its pieces stay in the library, outside any folder.
bool sf_folder_remove(SFApp *app, size_t index, char **error);

// Names of the files that could not be read, or NULL.
char *sf_library_broken(const SFApp *app);

// ---- Official library ----
// Free scores to browse and download. The list is an index that the app downloads from
// sf_official_url and hands over with sf_official_receive; the last one is kept in `home`.

typedef struct {
    const char *title, *composer, *collection; // in the current language; all strings are
    const char *license, *credit;              // valid until the next call of sf_official_item
    const char *path;                          // identifies the piece, also in a newer list
    const char *url;
    uint64_t bytes;
    uint8_t level;  // 1...5, 0 if unknown
    int64_t piece;  // index in the library, or -1 if it is not there
} SFOfficial;

char *sf_official_url(void); // of the index
// Reads a downloaded index and deletes the file. If it is damaged the old list stays.
bool sf_official_receive(SFApp *app, const char *path, char **error);
size_t sf_official_count(const SFApp *app);
bool sf_official_item(SFApp *app, size_t index, SFOfficial *out); // sorted by composer
// Whether every word of `query` fits, in either language. "op9 no2" and "9 2" find Op. 9 No. 2.
bool sf_official_matches(const SFApp *app, size_t index, const char *query);
// Adds a downloaded piece to the library, in the folder of its composer, and deletes the file.
// A file of the wrong size is refused. Returns the index in the library, or -1 and a message.
int64_t sf_official_install(SFApp *app, size_t index, const char *path, char **error);

// ---- Sounds ----
// One piano sound is built in, others are downloaded when chosen or imported by the user.
// To change: get the file onto the device (sf_sound_install for a download), load it with
// sf_voice_load on a background thread, then hand it over with sf_sound_use.

enum { SF_SOUND_BUILTIN = 0, SF_SOUND_DOWNLOAD = 1, SF_SOUND_IMPORTED = 2 };

typedef struct {
    const char *name, *about; // all strings are valid until the next call of sf_sound_item
    const char *path;         // NULL for the built-in sound
    const char *url;          // NULL unless it can be downloaded
    uint64_t bytes;
    uint8_t kind;
    bool ready;   // the file is on this device
    bool current; // chosen, also for the next start
} SFSound;

size_t sf_sound_count(const SFApp *app);
bool sf_sound_item(SFApp *app, size_t index, SFSound *out);
// Moves a finished download to its place. A file of the wrong size is refused and deleted.
bool sf_sound_install(SFApp *app, size_t index, const char *path, char **error);
// Copies a soundfont of the user. Load it with sf_voice_load first to know that it works.
// Returns the index, or -1 and a message.
int64_t sf_sound_import(SFApp *app, const char *path, char **error);
// If it was the current one, the built-in sound is chosen: load and use that one next.
bool sf_sound_remove(SFApp *app, size_t index, char **error);
// Why the sound chosen last time is not in use, once after the start, or NULL.
char *sf_sound_problem(SFApp *app);

// `path` NULL loads the built-in sound. Takes a while. On failure returns NULL and a message.
SFVoice *sf_voice_load(const char *path, uint32_t sample_rate, char **error);
void sf_voice_free(SFVoice *voice);
// Changes to this sound and remembers it; in the library it also plays a few notes. Always
// takes the voice, which must have the sample rate given to sf_app_new.
bool sf_sound_use(SFApp *app, size_t index, SFVoice *voice, char **error);

// ---- Screens ----

bool sf_open(SFApp *app, size_t index);
void sf_open_free_play(SFApp *app);
void sf_close(SFApp *app); // back to the library; silences everything

// Call once per frame. `host` is when the frame will be visible, `latency` the time from the
// audio clock to the ear (AVAudioSession.outputLatency).
void sf_update(SFApp *app, double host, double latency);
// Colour of each of the 128 keys: 0 up, 1 right hand, 2 left hand, 3 played by the user.
void sf_keys(const SFApp *app, uint8_t out[128]);
// Whether the picture changes by itself.
bool sf_busy(const SFApp *app);

void sf_set_volume(SFApp *app, int32_t percent); // 0...150
int32_t sf_volume(const SFApp *app);

// The user plays a key. Calls nest: a key held twice sounds until the second release.
void sf_press(SFApp *app, uint8_t midi, uint8_t velocity, double host);
void sf_release(SFApp *app, uint8_t midi, double host);
void sf_release_all(SFApp *app, double host);
// Semitones above the lowest C for a key of a US computer keyboard, or -1; and the reverse.
int32_t sf_typing_offset(uint32_t character);
uint32_t sf_typing_label(int32_t offset);

// ---- Score playback ----

typedef struct {
    double pos, end; // seconds at normal speed
    double tick;
    float scroll_x; // where the playhead is, in staff spaces
    uint32_t measure, measure_count; // measure counts from 0
    double bpm; // speed included
    double speed;
    double window; // seconds shown in the waterfall
    double loop_start, loop_end;
    bool playing, metronome;
    bool mute_right, mute_left;
    uint8_t loop; // 0 off, 1 only the start is set, 2 on
} SFPlayState;

bool sf_play_state(const SFApp *app, SFPlayState *out);
// Valid until the piece is closed.
bool sf_geometry(const SFApp *app, SFGeometry *out);
// Clefs, key and time signature that stay at the left. Valid until the next call.
const SFPrim *sf_header(SFApp *app, uint32_t measure, size_t *count, float *width);

void sf_play(SFApp *app, bool playing);
void sf_seek(SFApp *app, double seconds);
void sf_seek_measure(SFApp *app, int64_t measure);
void sf_step_measure(SFApp *app, int32_t delta);
// Dragging: playback is suspended between begin and end.
void sf_scrub_begin(SFApp *app);
void sf_scrub_to(SFApp *app, double seconds);
void sf_scrub_to_x(SFApp *app, float scroll_x);
void sf_scrub_end(SFApp *app);

// ---- Reading the score full screen ----
// The piece is broken into lines, which are shown as one long strip or as pages. It keeps to the
// playing position until the user looks elsewhere; starting to play or moving the position brings
// it back. Sizes are pixels, everything else staff spaces from the top left of the view.

typedef struct {
    uint32_t first, count; // its primitives
} SFSystem;

typedef struct {
    // In coordinates of their line: x from its left end, y = 0 is the top line of the treble
    // staff. Staves and brace are included; the height of the brace equals its y.
    const SFPrim *prims;
    size_t prim_count;
    const SFSystem *systems;
    size_t system_count;
} SFSheet;

typedef struct {
    uint32_t system;
    float x, y; // where the origin of the line is
} SFPlace;

typedef struct {
    const SFPlace *places; // the lines in sight, valid until the next call
    size_t place_count;
    float cursor_x, cursor_top, cursor_bottom;
    uint32_t page, page_count;
    bool cursor; // it is in sight
    bool following;
    bool paged;
    bool ahead; // the next note to play is in sight; only while it follows the player
    float ahead_left, ahead_top, ahead_right, ahead_bottom;
    const SFPrim *slips; // wrong notes, from the top left; valid until the next call
    size_t slip_count;
} SFReading;

// A comfortable staff space for a view that is `width` points wide, in points.
float sf_read_space(float width);
// Starts reading, or lays out again after a change of size, staying at the same measure. Returns
// the staff space used, which is smaller than `space` if a line would not fit. `paged` only
// counts at the start. Ends the validity of the last SFSheet.
float sf_read_layout(SFApp *app, float width, float height, float space, bool paged);
void sf_read_close(SFApp *app);
bool sf_sheet(const SFApp *app, SFSheet *out);
// As of the last sf_update.
bool sf_reading(SFApp *app, SFReading *out);
void sf_read_paged(SFApp *app, bool paged);
// A page, or in the strip a screenful or a single line, forward (1) or back (-1).
void sf_read_turn(SFApp *app, int32_t delta, bool line);
// Dragging the strip; `speed` is that of the finger when it leaves, per second. Down is positive.
void sf_read_drag(SFApp *app, float dy);
void sf_read_release(SFApp *app, float speed);
void sf_read_follow(SFApp *app);
// Whether the cursor goes where the user plays, on a MIDI keyboard for example, while the piece
// does not play by itself. Wrong notes are marked until they are played again. Holds for every
// piece until it is turned off, which also removes the marks.
void sf_read_listen(SFApp *app, bool on);
// Moves the playing position to the note at this point. False if there is no music.
bool sf_read_tap(SFApp *app, float x, float y);
void sf_set_speed(SFApp *app, double speed); // 0.2...2
void sf_set_window(SFApp *app, double seconds); // 1...12
void sf_set_mute(SFApp *app, bool left_hand, bool mute);
void sf_toggle_loop(SFApp *app); // start, then end, then off
void sf_set_metronome(SFApp *app, bool on);

// ---- Free play ----

typedef struct {
    uint8_t base; // the C where the computer keyboard starts
    double bpm;
    bool metronome, sustain;
    size_t note_count;
} SFFreeState;

typedef struct {
    const SFPrim *prims; // x relative to the playhead; colour with tick = 0
    size_t prim_count;
    const SFBlock *blocks; // seconds before now
    size_t block_count;
    float bass_y, top, bottom;
} SFLiveGeometry;

bool sf_free_state(const SFApp *app, SFFreeState *out);
// Notes that are still within `staff_seconds` / `fall_seconds`. Valid until the next call.
bool sf_live_geometry(SFApp *app, double host, double staff_seconds, double fall_seconds,
                      SFLiveGeometry *out);
void sf_free_octave(SFApp *app, int32_t delta);
void sf_free_sustain(SFApp *app, bool on);
void sf_free_metronome(SFApp *app, bool on, double bpm); // 30...240
void sf_free_clear(SFApp *app);

// ---- Audio thread ----

// Fills `frames` samples per channel; `right` may be NULL for mono. `host` is when the first
// sample is played.
void sf_render(SFRender *render, double host, float *left, float *right, uint32_t frames);

// ---- MIDI thread ----

// One complete MIDI 1.0 message.
void sf_midi_message(const SFMidi *midi, const uint8_t *bytes, size_t length);
// A keyboard was unplugged: release everything it held. Main thread.
void sf_midi_lost(SFApp *app, double host);

#ifdef __cplusplus
}
#endif

_Static_assert(sizeof(SFPrim) == 48, "SFPrim layout is shared with Rust and Metal");
_Static_assert(sizeof(SFBlock) == 32, "SFBlock layout is shared with Rust and Metal");

#endif
