.class public Ldev/arf/fixture/notes/AboutActivity;
.super Landroid/app/Activity;
.source "AboutActivity.kt"


# virtual methods
.method public constructor <init>()V
    .locals 0
    invoke-direct {p0}, Landroid/app/Activity;-><init>()V
    return-void
.end method

.method protected onCreate(Landroid/os/Bundle;)V
    .locals 3
    invoke-super {p0, p1}, Landroid/app/Activity;->onCreate(Landroid/os/Bundle;)V
    const/4 v0, 0x3
    invoke-virtual {p0, v0}, Ldev/arf/fixture/notes/AboutActivity;->setContentView(I)V
    return-void
.end method
