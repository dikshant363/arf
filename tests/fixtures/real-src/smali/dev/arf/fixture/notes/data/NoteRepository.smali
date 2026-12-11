.class public final Ldev/arf/fixture/notes/data/NoteRepository;
.super Ljava/lang/Object;
.source "NoteRepository.kt"

.method public static loadNotes()Ljava/util/List;
    .locals 5
    new-instance v0, Ljava/util/ArrayList;
    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V
    new-instance v1, Ldev/arf/fixture/notes/data/Note;
    const/4 v2, 0x1
    const-string v3, "First"
    const-string v4, "Body of first"
    invoke-direct {v1, v2, v3, v4}, Ldev/arf/fixture/notes/data/Note;-><init>(ILjava/lang/String;Ljava/lang/String;)V
    invoke-interface {v0, v1}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    new-instance v1, Ldev/arf/fixture/notes/data/Note;
    const/4 v2, 0x2
    const-string v3, "Second"
    const-string v4, "Body of second"
    invoke-direct {v1, v2, v3, v4}, Ldev/arf/fixture/notes/data/Note;-><init>(ILjava/lang/String;Ljava/lang/String;)V
    invoke-interface {v0, v1}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    return-object v0
.end method

.method public static loadNote(I)Ldev/arf/fixture/notes/data/Note;
    .locals 4
    new-instance v0, Ldev/arf/fixture/notes/data/Note;
    const-string v1, "Loaded"
    const-string v2, "Body"
    const/16 v3, 0x2a
    invoke-direct {v0, v3, v1, v2}, Ldev/arf/fixture/notes/data/Note;-><init>(ILjava/lang/String;Ljava/lang/String;)V
    return-object v0
.end method

.method public static saveNote(Ldev/arf/fixture/notes/data/Note;)Z
    .locals 1
    const/4 v0, 0x1
    return v0
.end method

.method public static deleteNote(I)Z
    .locals 1
    const/4 v0, 0x1
    return v0
.end method
