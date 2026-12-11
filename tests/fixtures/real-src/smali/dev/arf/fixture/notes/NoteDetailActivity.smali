.class public Ldev/arf/fixture/notes/NoteDetailActivity;
.super Landroid/app/Activity;
.source "NoteDetailActivity.kt"

.method public constructor <init>()V
    .locals 0
    invoke-direct {p0}, Landroid/app/Activity;-><init>()V
    return-void
.end method

.method protected onCreate(Landroid/os/Bundle;)V
    .locals 3
    invoke-super {p0, p1}, Landroid/app/Activity;->onCreate(Landroid/os/Bundle;)V
    invoke-virtual {p0}, Ldev/arf/fixture/notes/NoteDetailActivity;->getIntent()Landroid/content/Intent;
    move-result-object v0
    const-string v1, "note_id"
    invoke-virtual {v0, v1}, Landroid/content/Intent;->getStringExtra(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v2
    const/16 v2, 0x2a
    invoke-static {v2}, Ldev/arf/fixture/notes/data/NoteRepository;->loadNote(I)Ldev/arf/fixture/notes/data/Note;
    move-result-object v2
    return-void
.end method

.method public openAbout(Ljava/lang/String;)V
    .locals 3
    new-instance v0, Landroid/content/Intent;
    const-class v1, Ldev/arf/fixture/notes/AboutActivity;
    invoke-direct {v0, p0, v1}, Landroid/content/Intent;-><init>(Landroid/content/Context;Ljava/lang/Class;)V
    const-string v2, "version"
    invoke-virtual {v0, v2, p1}, Landroid/content/Intent;->putExtra(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;
    invoke-virtual {p0, v0}, Ldev/arf/fixture/notes/NoteDetailActivity;->startActivity(Landroid/content/Intent;)V
    return-void
.end method
