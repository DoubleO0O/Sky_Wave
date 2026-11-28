use midi_core::{NoteId, Phrase, PhraseRef, Tick};

#[test]
fn note_edits_preserve_ids_and_original_phrase() {
    let (phrase, id) = Phrase::new()
        .add_note(Tick(10), Tick(20), 60, 100, 0)
        .unwrap();
    let moved = phrase
        .move_note(id, 5)
        .unwrap()
        .resize_note(id, Tick(30))
        .unwrap()
        .set_velocity(id, 80)
        .unwrap()
        .transpose(2)
        .unwrap();
    let original = phrase.note(id).unwrap();
    let edited = moved.note(id).unwrap();
    assert_eq!(id, NoteId(1));
    assert_eq!(original.start, Tick(10));
    assert_eq!(original.duration, Tick(20));
    assert_eq!(original.pitch, 60);
    assert_eq!(
        (edited.start, edited.duration, edited.velocity, edited.pitch),
        (Tick(15), Tick(30), 80, 62)
    );
}

#[test]
fn shared_phrase_edit_propagates_until_make_independent() {
    let (phrase, id) = Phrase::new()
        .add_note(Tick(0), Tick(10), 60, 100, 0)
        .unwrap();
    let mut left = PhraseRef::from_phrase(phrase);
    let right = left.clone();
    left.move_note(id, 12).unwrap();
    assert_eq!(right.note(id).unwrap().unwrap().start, Tick(12));
    left.make_independent().unwrap();
    left.move_note(id, 8).unwrap();
    assert_eq!(left.note(id).unwrap().unwrap().start, Tick(20));
    assert_eq!(right.note(id).unwrap().unwrap().start, Tick(12));
}
