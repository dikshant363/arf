.class public Ldev/arf/fixture/tasks/TaskEditActivity;
.super Landroid/app/Activity;
.source "TaskEditActivity.kt"

# static field holding the return route (edit -> list, back pattern)
.field public static final ROUTE_BACK:Ljava/lang/String; = "tasks/back"


# virtual methods
.method public constructor <init>()V
    .locals 0
    invoke-direct {p0}, Landroid/app/Activity;-><init>()V
    return-void
.end method

.method protected onCreate(Landroid/os/Bundle;)V
    .locals 3
    invoke-super {p0, p1}, Landroid/app/Activity;->onCreate(Landroid/os/Bundle;)V
    invoke-virtual {p0}, Ldev/arf/fixture/tasks/TaskEditActivity;->getIntent()Landroid/content/Intent;
    move-result-object v0
    const-string v1, "task_id"
    invoke-virtual {v0, v1}, Landroid/content/Intent;->getStringExtra(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v2
    const/16 v2, 0x2a
    invoke-static {v2}, Ldev/arf/fixture/tasks/data/TaskRepository;->loadTask(I)Ldev/arf/fixture/tasks/data/Task;
    move-result-object v2
    return-void
.end method

.method public saveTask(Ljava/lang/String;)V
    .locals 3
    invoke-static {p1}, Ldev/arf/fixture/tasks/data/TaskRepository;->saveTask(Ljava/lang/String;)Z
    move-result-object v0
    invoke-virtual {p0}, Ldev/arf/fixture/tasks/TaskEditActivity;->finish()V
    return-void
.end method

.method public cancelEdit()V
    .locals 0
    invoke-virtual {p0}, Ldev/arf/fixture/tasks/TaskEditActivity;->finish()V
    return-void
.end method
