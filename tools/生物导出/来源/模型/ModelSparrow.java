// 农夫琐事2（Eugene，保留所有权利）
public static LayerDefinition createBodyLayer() {
    MeshDefinition mesh = new MeshDefinition();
    PartDefinition root = mesh.getRoot();
    PartDefinition bird = root.addOrReplaceChild("bird", CubeListBuilder.create(), PartPose.offset(0.0F, 24.0F, 0.0F));
    PartDefinition unused1 = bird.addOrReplaceChild("body", CubeListBuilder.create().texOffs(0, 0).addBox(-1.5F, -2.0F, -2.5F, 5.0F, 4.0F, 5.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(-1.0F, -4.0F, 0.0F, -0.6545F, 0.0F, 0.0F));
    PartDefinition head = bird.addOrReplaceChild("head", CubeListBuilder.create().texOffs(20, 0).addBox(-1.5F, -3.0F, -2.5F, 3.0F, 3.0F, 3.0F, new CubeDeformation(0.0F)).texOffs(10, 21).addBox(0.0F, -6.0F, -2.5F, 0.0F, 3.0F, 3.0F, new CubeDeformation(0.0F)), PartPose.offset(0.0F, -5.0F, -1.5F));
    PartDefinition unused2 = head.addOrReplaceChild("bill", CubeListBuilder.create().texOffs(16, 9).addBox(-0.5F, -0.5F, -0.5F, 1.0F, 1.0F, 1.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(0.0F, -1.0F, -2.65F, -0.6155F, -0.5236F, -0.6155F));
    PartDefinition unused3 = bird.addOrReplaceChild("left_wing", CubeListBuilder.create().texOffs(12, 14).addBox(-1.0F, -3.0F, -1.0F, 1.0F, 3.0F, 5.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(3.0F, -4.0F, -1.0F, -0.7854F, 0.0F, 0.0F));
    PartDefinition unused4 = bird.addOrReplaceChild("right_wing", CubeListBuilder.create().texOffs(0, 14).addBox(0.0F, -3.0F, -1.0F, 1.0F, 3.0F, 5.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(-3.0F, -4.0F, -1.0F, -0.7854F, 0.0F, 0.0F));
    PartDefinition unused5 = bird.addOrReplaceChild("tail", CubeListBuilder.create().texOffs(0, 9).addBox(-2.0F, 0.0F, -2.5F, 3.0F, 0.0F, 5.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(0.5F, -2.0F, 3.5F, -0.48F, 0.0F, 0.0F));
    PartDefinition unused6 = bird.addOrReplaceChild("left_leg", CubeListBuilder.create().texOffs(0, 21).addBox(-1.0F, 0.0F, -2.0F, 2.0F, 3.0F, 3.0F, new CubeDeformation(0.0F)), PartPose.offset(1.0F, -3.0F, 0.0F));
    PartDefinition unused7 = bird.addOrReplaceChild("right_leg", CubeListBuilder.create().texOffs(20, 6).addBox(-1.0F, 0.0F, -2.0F, 2.0F, 3.0F, 3.0F, new CubeDeformation(0.0F)), PartPose.offset(-1.0F, -3.0F, 0.0F));
    return LayerDefinition.create(mesh, 64, 64);
}
