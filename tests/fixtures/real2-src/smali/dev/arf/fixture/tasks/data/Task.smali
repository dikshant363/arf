.class public final Ldev/arf/fixture/tasks/data/Task;
.super Ljava/lang/Object;
.source "Task.kt"

.field public final id:I.end field

.field public final title:Ljava/lang/String;
.end field

.field public final body:Ljava/lang/String;
.end field

.method public constructor <init>(ILjava/lang/String;Ljava/lang/String;)V
    .locals 0
    iput p1, p0, Ldev/arf/fixture/tasks/data/Task;->id:I
    iput-object p2, p0, Ldev/arf/fixture/tasks/data/Task;->title:Ljava/lang/String;
    iput-object p3, p0, Ldev/arf/fixture/tasks/data/Task;->body:Ljava/lang/String;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
