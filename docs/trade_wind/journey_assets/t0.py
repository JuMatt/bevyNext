import bpy
print(bpy.app.version_string, bpy.data.filepath, [o.name for o in bpy.data.objects][:20], bpy.context.scene.render.engine)
print([e.identifier for e in bpy.types.RenderSettings.bl_rna.properties['engine'].enum_items])
