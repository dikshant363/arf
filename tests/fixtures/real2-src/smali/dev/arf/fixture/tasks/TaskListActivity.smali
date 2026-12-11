.class public Ldev/arf/fixture/tasks/TaskListActivity;
.super Landroid/app/Activity;
.source "TaskListActivity.kt"

# static field holding navigation target route (list -> edit)
.field public static final ROUTE_EDIT:Ljava/lang/String; = "tasks/edit"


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
    invoke-virtual {p0, v0}, Ldev/arf/fixture/tasks/TaskListActivity;->setContentView(I)V
    invoke-static {}, Ldev/arf/fixture/tasks/data/TaskRepository;->loadTasks()Ljava/util/List;
    move-result-object v0
    return-void
.end method

.method public openEdit(Ldev/arf/fixture/tasks/data/Task;)V
    .locals 3
    new-instance v0, Landroid/content/Intent;
    const-class v1, Ldev/arf/fixture/tasks/TaskEditActivity;
    invoke-direct {v0, p0, v1}, Landroid/content/Intent;-><init>(Landroid/content/Context;Ljava/lang/Class;)V
    const-string v2, "task_id"
    invoke-virtual {v0, v2, p1}, Landroid/content/Intent;->putExtra(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;
    invoke-virtual {p0, v0}, Ldev/arf/fixture/tasks/TaskListActivity;->startActivity(Landroid/content/Intent;)V
    return-void
.end method

.method public openStats(Ljava/lang/String;)V
    .locals 3
    new-instance v0, Landroid/content/Intent;
    const-class v1, Ldev/arf/fixture/tasks/StatsActivity;
    invoke-direct {v0, p0, v1}, Landroid/content/Intent;-><init>(Landroid/content/Context;Ljava/lang/Class;)V
    const-string v2, "range"
    invoke-virtual {v0, v2, p1}, Landroid/content/Intent;->putExtra(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;
    invoke-virtual {p0, v0}, Ldev/arf/fixture/tasks/TaskListActivity;->startActivity(Landroid/content/Intent;)V
    return-void
.end method
