"""Bake independent HDR lighting circuits from the editable Unreal levels."""
import json
import time
from pathlib import Path
import unreal as ue

project = Path(ue.Paths.convert_relative_path_to_full(ue.Paths.project_dir()))
# A second sample close to the rack captures the nearby woodwork and
# lights. Both cubes use the same world axes. Coordinates are x,y,z metres
# in Bluefin room space, from Camera::at_receiver at neutral rotation.
listening = {'Den': (3.128,1.218,1.462), 'StudioLoft': (2.431,1.29,1.116),
             'HiFi': (-2.402,1.266,1.116), 'Penthouse': (.784,1.053,-.52)}
secondary = '-BluefinListening' in ue.SystemLibrary.get_command_line()
# Sample near the reflective furniture too. These anchors also drive the
# parallax correction in the player, so save the exact coordinates.
surface = {'Den': (0.,1.13,-1.29), 'Parlor': (0.,1.12,-.91),
           'StudioLoft': (.04,1.15,-.88), 'HiFi': (.04,1.15,-.88),
           'Theater': (0.,1.52,-1.55), 'Penthouse': (.085,.956,-.60)}
close = '-BluefinSurface' in ue.SystemLibrary.get_command_line()
assert not (secondary and close)
out = project / 'Saved' / ('Surface9' if close else 'Listening21' if secondary else 'Radiance20')
# A stale EXR must never satisfy the asynchronous capture check.
out.mkdir(parents=True, exist_ok=False)
actors = ue.get_editor_subsystem(ue.EditorActorSubsystem)
editor = ue.get_editor_subsystem(ue.UnrealEditorSubsystem)
levels = ue.get_editor_subsystem(ue.LevelEditorSubsystem)
system = ue.SystemLibrary
assert system.get_console_variable_int_value("r.PathTracing")
assert system.get_console_variable_int_value("r.RayTracing")
rooms = ['Den', 'Parlor', 'StudioLoft', 'HiFi', 'Theater', 'Penthouse']
if secondary:
    rooms = list(listening)
groups = ['Fixture','Window','Display','Backlight','Candle']
axes = [(0,0),(0,90),(0,180),(0,270),(90,0),(-90,0)]
samples = 256 if secondary or close else 128
size = 320
waiting = None
active = None
queue = []
report = {}


def configure(name):
    if not levels.load_level('/Game/Interiors/'+name):
        raise RuntimeError(name)
    stage = next(a for a in actors.get_all_level_actors() if isinstance(a,ue.UsdStageActor))
    camera = stage.get_generated_component('/Room/Seat')
    pos = camera.get_world_location()
    if secondary or close:
        x, y, z = (surface if close else listening)[name]
        pos = ue.Vector(x*100., z*100., y*100.)
    angle = camera.get_world_rotation()
    ue.log(f'BF seat {name} {pos} {angle}')
    levels.editor_set_game_view(True)
    world = editor.get_editor_world()
    for a in actors.get_all_level_actors():
        if isinstance(a,(ue.DirectionalLight,ue.SkyLight,ue.SkyAtmosphere)):
            a.set_is_temporarily_hidden_in_editor(True)
    lights = {}
    for group in groups:
        array = []
        for index in range(36):
            c = stage.get_generated_component(f'/Room/{group}_{index:02}')
            if c:
                array.append(c)
        if array:
            lights[group] = array
    report[name] = {g:len(ls) for g,ls in lights.items()}
    ue.log('BF circuits '+str(report[name]))
    if not lights:
        raise RuntimeError(name+' lights missing')
    volume = actors.spawn_actor_from_class(ue.PostProcessVolume, ue.Vector(0,0,0))
    volume.set_editor_property('unbound', True)
    settings = volume.get_editor_property('settings')
    for key,value in [('auto_exposure_method',ue.AutoExposureMethod.AEM_MANUAL),
                      ('auto_exposure_apply_physical_camera_exposure',False),
                      ('auto_exposure_bias',0.),('vignette_intensity',0.),
                      ('bloom_intensity',0.),('lens_flare_intensity',0.)]:
        settings.set_editor_property('override_'+key,True)
        settings.set_editor_property(key,value)
    volume.set_editor_property('settings', settings)
    for cmd in ('viewmode pathtracing','ShowFlag.BillboardSprites 0','ShowFlag.LightRadius 0',
                'r.PathTracing.MaxBounces 10',f'r.PathTracing.SamplesPerPixel {samples}',
                'r.PathTracing.Denoiser 1', 'r.PathTracing.VisibleLights 0',
                'r.BufferVisualizationOverviewTargets PreTonemapHDRColor',
                f'r.HighResScreenshotDelay {samples+8}'):
        system.execute_console_command(world, cmd)
    # Let USD material translation, shader compilation and texture streaming
    # settle outside the accumulation used for any shipped face.
    system.execute_console_command(world,"r.PathTracing.EnableEmissive 0")
    system.execute_console_command(world,"r.Streaming.FullyLoadUsedTextures 1")
    queue.append(('Warmup',0))
    queue.extend((group,face) for group in lights for face in range(6))
    return name, lights, pos, angle, world


def stop():
    ue.unregister_slate_post_tick_callback(handle)
    ue.EditorPythonScripting.set_keep_python_script_alive(False)


def tick(_):
    global waiting, timeout, active
    try:
        if waiting:
            if (out / (waiting+'_PreTonemapHDRColor.exr')).is_file():
                ue.log('BF written '+str(list(out.glob(waiting+'*'))))
                waiting = None
                return
            elif time.monotonic() < timeout:
                return
            else:
                raise RuntimeError('Timeout for '+waiting)
        if not queue:
            if not rooms:
                (out/'report.json').write_text(json.dumps(report,indent=2))
                if close:
                    (out/'anchors.json').write_text(json.dumps(surface,indent=2))
                stop()
                return
            active = configure(rooms.pop(0))
        name, lights, pos, angle, world = active
        source, face = queue.pop(0)
        if not face:
            for g,ls in lights.items():
                for l in ls:
                    l.set_visibility(source=='Warmup' or g==source,False)
        pitch, yaw = axes[face]
        editor.set_level_viewport_camera_info(pos,ue.Rotator(roll=0.,pitch=pitch,yaw=angle.yaw+yaw))
        waiting = f'{name}-{source}-{face}'
        timeout = time.monotonic()+80
        system.execute_console_command(world, f'HighResShot {size}x{size} 0 0 0 0 0 1 1 0 filename="{out / waiting}.png"')
    except Exception as e:
        ue.log_error('BF failed '+str(e))
        stop()


ue.EditorPythonScripting.set_keep_python_script_alive(True)
handle = ue.register_slate_post_tick_callback(tick)
