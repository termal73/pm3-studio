# Area lf (own work package). Keys prefixed "lf-".

## Key store (kst-)
kst-title = Saved keys
kst-sub = Keys you entered or imported yourself, grouped by card family. The app never ships, downloads or guesses keys.
kst-count = { $n ->
    [one] 1 key
   *[other] { $n } keys
}
kst-empty = No { $family } keys yet.
kst-reveal = Show full keys
kst-col-label = Label
kst-col-key = Key
kst-col-kind = Type
kst-col-site = Site
kst-key-no = Key number
kst-notes = Notes
kst-add = Add a key
kst-save = Save key
kst-saved = Key saved
kst-copy = Copy key
kst-import = Import dictionary…
kst-import-tip = .dic files or Flipper dictionaries (mf_classic_dict.nfc, mf_classic_dict_user.nfc, mf_ultralight_c_dict.nfc): one key per line
kst-filter = Key dictionaries
kst-imported = Imported { $n } new keys ({ $skipped } lines not valid for this family)
kst-export = Export .dic…
kst-export-ack = I understand the exported file contains the keys in clear text
kst-privacy = Stored in the data folder (keys/). Never included in the library or in dump exports unless you turn it on.
kst-delete-confirm = Delete this key from the store?
kst-picker = Key store ({ $n })
kst-picker-empty = No saved keys
kst-other-hint = Other family (name)
kst-other-use = Use
kst-err-hex = The key must be hexadecimal with an even number of digits
kst-err-len = A length of { $n } bytes is not valid for this family

## Batch mode (batch-)
batch-rows = { $n ->
    [one] 1 read
   *[other] { $n } reads
}
batch-running = Reading… present the next card
batch-export = Export CSV…
batch-clear = Clear
batch-skip-repeats = Ignore consecutive repeated reads
batch-empty = No reads yet. Press "Batch mode" and present cards to the antenna one by one.
batch-time = Time (UTC)
batch-note = Name / note
batch-note-hint = optional
