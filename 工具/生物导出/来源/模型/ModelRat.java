// 农夫琐事2（Eugene，保留所有权利）
public static LayerDefinition createBodyLayer() {
    MeshDefinition mesh = new MeshDefinition();
    PartDefinition meshRoot = mesh.getRoot();
    PartDefinition root = meshRoot.addOrReplaceChild("rat", CubeListBuilder.create(), PartPose.offset(0.0F, 20.5076F, 1.41318F));
    PartDefinition head = root.addOrReplaceChild("head", CubeListBuilder.create().texOffs(19, 8).addBox(-2.0F, -0.93333F, -0.50833F, 4.0F, 3.0F, 2.0F, new CubeDeformation(0.0F)), PartPose.offset(0.0F, 0.17573F, -4.97985F));
    PartDefinition unused1 = head.addOrReplaceChild("ear_right", CubeListBuilder.create().texOffs(0, 0).addBox(-1.1F, -1.0F, -0.05F, 2.0F, 2.0F, 0.01F, new CubeDeformation(0.0F)).texOffs(1, 4).addBox(-1.1F, -1.0F, 0.04F, 2.0F, 2.0F, 0.01F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(2.44035F, -1.73638F, 0.84167F, 0.13393F, -0.46231F, -0.29336F));
    PartDefinition unused2 = head.addOrReplaceChild("ear_left", CubeListBuilder.create().texOffs(0, 0).addBox(-0.9F, -1.0F, -0.05F, 2.0F, 2.0F, 0.01F, new CubeDeformation(0.0F)).texOffs(2, 3).addBox(-0.9F, -1.0F, 0.04F, 2.0F, 2.0F, 0.01F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(-2.44035F, -1.73638F, 0.84167F, 0.13393F, 0.46231F, 0.29336F));
    PartDefinition mouth = head.addOrReplaceChild("mouth", CubeListBuilder.create().texOffs(9, 0).addBox(-1.5F, -1.0F, -0.825F, 3.0F, 2.0F, 2.0F, new CubeDeformation(0.0F)), PartPose.offset(-0.05F, 0.96667F, -1.68333F));
    PartDefinition body = root.addOrReplaceChild("body", CubeListBuilder.create(), PartPose.offset(0.0F, -0.6576F, -0.56318F));
    PartDefinition unused3 = body.addOrReplaceChild("main_body", CubeListBuilder.create().texOffs(0, 7).addBox(-3.0F, -2.5F, -3.5F, 6.0F, 5.0F, 7.0F, new CubeDeformation(0.0F)), PartPose.offset(0.0F, 0.6576F, 0.56318F));
    PartDefinition frontLegs = body.addOrReplaceChild("front_legs", CubeListBuilder.create(), PartPose.offset(0.0F, 4.15F, -0.85F));
    PartDefinition leftLegFront = frontLegs.addOrReplaceChild("left_leg_front", CubeListBuilder.create(), PartPose.offset(1.5F, -7.1F, -0.8F));
    PartDefinition unused4 = leftLegFront.addOrReplaceChild("left_wing_rotation", CubeListBuilder.create(), PartPose.offsetAndRotation(-0.5F, 4.5F, -1.35F, 0.0F, 3.1415927F, 0.0F));
    PartDefinition unused5 = leftLegFront.addOrReplaceChild("left_wing_rotation2", CubeListBuilder.create().texOffs(17, 2).addBox(-0.75F, -0.5F, -2.75F, 1.0F, 2.0F, 2.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(-0.5F, 5.6F, -1.35F, 0.0F, 3.1415927F, 0.0F));
    PartDefinition rightLegFront = frontLegs.addOrReplaceChild("right_leg_front", CubeListBuilder.create(), PartPose.offset(-1.5F, -7.1F, -0.8F));
    PartDefinition unused6 = rightLegFront.addOrReplaceChild("right_wing_rotation", CubeListBuilder.create(), PartPose.offsetAndRotation(0.0F, 2.5F, 0.0F, 0.0F, -3.1415927F, 0.0F));
    PartDefinition unused7 = rightLegFront.addOrReplaceChild("right_wing_rotation2", CubeListBuilder.create().texOffs(17, 2).addBox(-0.25F, -0.5F, -2.75F, 1.0F, 2.0F, 2.0F, new CubeDeformation(0.0F)), PartPose.offsetAndRotation(0.5F, 5.6F, -1.35F, 0.0F, -3.1415927F, 0.0F));
    PartDefinition rearLegs = body.addOrReplaceChild("left_legs", CubeListBuilder.create(), PartPose.offset(0.0F, 4.15F, -0.85F));
    PartDefinition unused8 = rearLegs.addOrReplaceChild("right_leg", CubeListBuilder.create().texOffs(1, 1).addBox(-0.32807F, 0.59802F, -0.03617F, 1.0F, 3.0F, 2.0F, new CubeDeformation(0.0F)).texOffs(27, 1).addBox(-0.32807F, 2.59802F, -1.03617F, 1.0F, 1.0F, 1.0F, new CubeDeformation(0.0F)), PartPose.offset(1.32807F, -3.59802F, 2.91117F));
    PartDefinition unused9 = rearLegs.addOrReplaceChild("left_leg", CubeListBuilder.create().texOffs(1, 1).addBox(-0.67193F, 0.59802F, -0.03617F, 1.0F, 3.0F, 2.0F, new CubeDeformation(0.0F)).texOffs(27, 1).addBox(-0.67193F, 2.59802F, -1.03617F, 1.0F, 1.0F, 1.0F, new CubeDeformation(0.0F)), PartPose.offset(-1.32807F, -3.59802F, 2.91117F));
    PartDefinition unused10 = body.addOrReplaceChild("tail", CubeListBuilder.create().texOffs(0, 22).addBox(-0.5F, 0.74558F, -3.10727F, 1.0F, 1.0F, 9.0F, new CubeDeformation(0.0F)), PartPose.offset(0.0F, 0.89484F, 6.18705F));
    return LayerDefinition.create(mesh, 64, 64);
}
