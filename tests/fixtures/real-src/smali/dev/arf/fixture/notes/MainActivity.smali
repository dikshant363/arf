.class public Ldev/arf/fixture/notes/MainActivity;
.super Landroid/app/Activity;
.source "MainActivity.kt"

# static field holding navigation target route
.field public static final ROUTE_DETAIL:Ljava/lang/String; = "notes/detail"


# virtual methods
.method public constructor <init>()V
    .locals 0
    invoke-direct {p0}, Landroid/app/Activity;-><init>()V
    return-void
.end method

.method protected onCreate(Landroid/os/Bundle;)V
    .locals 3
    invoke-super {p0, p1}, Landroid/app/Activity;->onCreate(Landroid/os/Bundle;)V
    const/4 v0, 0x1
    invoke-virtual {p0, v0}, Ldev/arf/fixture/notes/MainActivity;->setContentView(I)V
    invoke-static {}, Ldev/arf/fixture/notes/data/NoteRepository;->loadNotes()Ljava/util/List;
    move-result-object v0
    invoke-static {}, Ldev/arf/fixture/notes/data/NoteRepository;->loadNote(I)Ldev/arf/fixture/notes/data/Note;
    move-result-object v0
    invoke-virtual {p0, v0}, Ldev/arf/fixture/notes/MainActivity;->openDetail(Ldev/arf/fixture/notes/data/Note;)V
    return-void
.end method

.method public openDetail(Ldev/arf/fixture/notes/data/Note;)V
    .locals 3
    new-instance v0, Landroid/content/Intent;
    const-class v1, Ldev/arf/fixture/notes/NoteDetailActivity;
    invoke-direct {v0, p0, v1}, Landroid/content/Intent;-><init>(Landroid/content/Context;Ljava/lang/Class;)V
    const-string v2, "note_id"
    const-string v2, "note_id"
    invoke-virtual {v0, v2, p1}, Landroid/content/Intent;->putExtra(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;
    invoke-virtual {p0, v0}, Ldev/arf/fixture/notes/MainActivity;->startActivity(Landroid/content/Intent;)V
    return-void
.end method

.method public openAbout(Ljava/lang/String;)V
    .locals 3
    new-instance v0, Landroid/content/Intent;
    const-class v1, Ldev/arf/fixture/notes/AboutActivity;
    invoke-direct {v0, p0, v1}, Landroid/content/Intent;-><init>(Landroid/content/Context;Ljava/lang/Class;)V
    const-string v2, "version"
    invoke-virtual {v0, v2, p1}, Landroid/content/Intent;->putExtra(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;
    invoke-virtual {p0, v0}, Ldev/arf/fixture/notes/MainActivity;->startActivity(Landroid/content/Intent;)V
    return-void
.end method
