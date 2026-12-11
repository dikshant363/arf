.class public final Ldev/arf/fixture/tasks/data/TaskRepository;
.super Ljava/lang/Object;
.source "TaskRepository.kt"

.method public static loadTasks()Ljava/util/List;
    .locals 5
    new-instance v0, Ljava/util/ArrayList;
    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V
    new-instance v1, Ldev/arf/fixture/tasks/data/Task;
    const/4 v2, 0x1
    const-string v3, "Buy milk"
    const-string v4, "Two liters"
    invoke-direct {v1, v2, v3, v4}, Ldev/arf/fixture/tasks/data/Task;-><init>(ILjava/lang/String;Ljava/lang/String;)V
    invoke-interface {v0, v1}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    new-instance v1, Ldev/arf/fixture/tasks/data/Task;
    const/4 v2, 0x2
    const-string v3, "Ship ARF"
    const-string v4, "Phase 8"
    invoke-direct {v1, v2, v3, v4}, Ldev/arf/fixture/tasks/data/Task;-><init>(ILjava/lang/String;Ljava/lang/String;)V
    invoke-interface {v0, v1}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    return-object v0
.end method

.method public static loadTask(I)Ldev/arf/fixture/tasks/data/Task;
    .locals 3
    const/4 v0, 0x1
    const-string v1, "Buy milk"
    const-string v2, "Two liters"
    invoke-static {v0, v1, v2}, Ldev/arf/fixture/tasks/data/TaskRepository;->buildTask(ILjava/lang/String;Ljava/lang/String;)Ldev/arf/fixture/tasks/data/Task;
    move-result-object v3
    return-object v3
.end method

.method public static buildTask(ILjava/lang/String;Ljava/lang/String;)Ldev/arf/fixture/tasks/data/Task;
    .locals 1
    new-instance v0, Ldev/arf/fixture/tasks/data/Task;
    invoke-direct {v0, p0, p1, p2}, Ldev/arf/fixture/tasks/data/Task;-><init>(ILjava/lang/String;Ljava/lang/String;)V
    return-object v0
.end method

.method public static saveTask(Ljava/lang/String;)Z
    .locals 1
    const/4 v0, 0x1
    return v0
.end method
