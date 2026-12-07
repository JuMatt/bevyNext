exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())
exec(open(JOB+'/human.py').read())
reset()
def crew_mats(skin_hex, cloth_hex, seed, hair_hex='0d0c0c', aged=False, cloth2='7a3b28'):
    return [mat('skin_'+skin_hex+('a' if aged else ''),image=face_tex(skin_hex,seed,aged=aged),rough=0.6), mat('hair_'+hair_hex,hexc(hair_hex),0.6),
            mat('tapa_'+cloth_hex,hexc(cloth_hex),0.95), mat('hei_leaf',hexc('2f5a22'),0.6), mat('hei_flower',hexc('f1eee2'),0.7),
            mat('paddle_wood',hexc('4a3526'),0.8), mat('tapa_'+cloth2,hexc(cloth2),0.95)]
H=1.72
a=person('p_stand',dict(H=H,hair='knot',wrap='maro',look=(0.3,0.05)),crew_mats('8a5a3c','d8cdb4',1),loc=(0,0,0))
k=H/1.72
sit=dict(H=1.62,female=True,hair='long',wrap='maro_long',chest=True,wreath='flowers',girth=0.95,pelvis=(0,0,0.095),
         lf=(0.10,0.34,0.06),rf=(-0.08,0.40,0.05),lk=(-1,0.5,0.3),rk=(1,0.5,0.3),lfd=(0.9,0.3,0),rfd=(-0.9,0.3,0),lfn=(0,-0.5,0.85),rfn=(0,-0.5,0.85),
         lh=(-0.22,0.30,0.20),rh=(0.22,0.30,0.20),le=(-1,-0.3,0),re=(1,-0.3,0),look=(-0.2,0.1))
b=person('p_sit',sit,crew_mats('7a4c30','b89868',2),loc=(1.0,0,0))
c=person('p_child',dict(H=1.1,child=True,head_scale=1.22,hair='short',wrap='maro',girth=0.95,lod=0),crew_mats('8a5a3c','d8cdb4',1),loc=(-0.9,0,0),yaw=-0.4)
print('TRIS', tri_count(), [(o.name,tri_count([o])) for o in bpy.data.objects])
preview('th',views=((25,8),(150,10)))
preview('th_face',views=((15,5),),pts=[V((-0.15,0,1.45)),V((0.15,0.1,1.75))])
preview('th_face2',views=((60,5),),pts=[V((0.85,0,0.95)),V((1.15,0.1,1.25))])
