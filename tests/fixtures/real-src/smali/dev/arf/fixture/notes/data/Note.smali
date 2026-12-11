.class public final Ldev/arf/fixture/notes/data/Note;
.super Ljava/lang/Object;
.source "Note.kt"

.field public final id:I.end field

.field public final title:Ljava/lang/String;
.end field

.field public final body:Ljava/lang/String;
.end field

.method public constructor <init>(ILjava/lang/String;Ljava/lang/String;)V
    .locals 0
    iput p1, p0, Ldev/arf/fixture/notes/data/Note;->id:I
    iput-object p2, p0, Ldev/arf/fixture/notes/data/Note;->title:Ljava/lang/String;
    iput-object p3, p0, Ldev/arf/fixture/notes/data/Note;->body:Ljava/lang/String;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
