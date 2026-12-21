// 农夫琐事2（Eugene，保留所有权利）
public static LayerDefinition createBodyLayer() {
    MeshDefinition mesh = new MeshDefinition();
    PartDefinition root = mesh.getRoot();
    PartDefinition scarecrow = root.addOrReplaceChild("scarecrow", CubeListBuilder.create(), PartPose.offsetAndRotation(0.0F, 24.0F, 0.0F, 0.0F, 0.0F, -0.0524F));
    PartDefinition unused1 = scarecrow.addOrReplaceChild("post", CubeListBuilder.create().texOffs(24, 44).addBox(-1.0F, -18.0F, -1.0F, 2.0F, 18.0F, 2.0F, new CubeDeformation(0.0F)), PartPose.offset(0.0F, 0.0F, 0.0F));
    PartDefinition body = scarecrow.addOrReplaceChild("body", CubeListBuilder.create().texOffs(38, 28).addBox(-4.0F, -5.0F, -2.5F, 8.0F, 11.0F, 5.0F, new CubeDeformation(0.0F)).texOffs(0, 19).addBox(-1.0F, -8.0F, -1.0F, 2.0F, 4.0F, 2.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(0.0F, -20.0F, 0.0F, 0.0F, 0.0F, -0.0175F));
    PartDefinition unused2 = body.addOrReplaceChild("left_hay_tuft", CubeListBuilder.create().texOffs(20, 4).addBox(0.60255F, -4.84505F, -1.5F, 1.5F, 4.0F, 3.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(4.0F, 2.0F, 0.0F, 0.0F, 0.0F, -0.2094F));
    PartDefinition unused3 = body.addOrReplaceChild("right_hay_tuft", CubeListBuilder.create().texOffs(22, 3).addBox(-1.0F, -1.0F, -1.5F, 1.5F, 4.0F, 3.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(-4.0F, -2.0F, 0.0F, 0.0F, 0.0F, 0.2094F));
    PartDefinition unused4 = body.addOrReplaceChild("left_arm", CubeListBuilder.create().texOffs(32, 44).addBox(0.1396F, -4.99756F, -1.0F, 11.0F, 2.0F, 2.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(3.25F, 0.0F, 0.0F, 0.0F, 0.0F, 0.0349F));
    PartDefinition unused5 = body.addOrReplaceChild("right_arm", CubeListBuilder.create().texOffs(32, 44).addBox(-10.58189F, -4.97809F, -1.0F, 11.0F, 2.0F, 2.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(-4.0F, 0.0F, 0.0F, 0.0F, 0.0F, -0.0349F));
    PartDefinition unused6 = body.addOrReplaceChild("head", CubeListBuilder.create().texOffs(32, 12).addBox(-4.0F, -8.0F, -4.0F, 8.0F, 8.0F, 8.0F, new CubeDeformation(0.0F)).texOffs(0, 19).addBox(-1.0F, -10.0F, -1.0F, 2.0F, 2.0F, 2.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(0.0F, -5.0F, 0.0F, 0.0F, -0.0873F, -0.0349F));
    PartDefinition unused7 = root.addOrReplaceChild("headwear2", CubeListBuilder.create().texOffs(32, 48).addBox(-8.0F, -8.0F, -6.0F, 16.0F, 16.0F, 0.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(-1.5F, -1.0F, 0.0F, -1.56241F, -0.08686F, -0.09636F));
    PartDefinition unused8 = root.addOrReplaceChild("headwear3", CubeListBuilder.create().texOffs(32, 0).addBox(-4.0F, -10.0F, -4.0F, 8.0F, 4.0F, 8.0F, new CubeDeformation(0.51F)), PartPose.offsetAndRotation(-1.5F, -1.0F, 0.0F, 0.00838F, -0.08686F, -0.09636F));
    return LayerDefinition.create(mesh, 64, 64);
}
