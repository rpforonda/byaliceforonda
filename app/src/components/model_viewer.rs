//! A 3D proof, drawn with WebGL 2 and no libraries. Fetched like [`super::proof_image`] (the
//! customer's token only in a header), unpacked by [`crate::mesh`], and turned by dragging, the
//! mouse wheel, the arrow keys or the buttons below it.

use leptos::html;
use leptos::prelude::*;

#[derive(Clone, PartialEq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum Shown {
    Loading,
    Ready(String),
    Failed(String),
}

/// `src`: the API URL of the proof. `token`: sent as `x-order-token` when present.
#[component]
pub fn ModelViewer(
    src: String,
    #[prop(optional, into)] token: Option<String>,
    #[prop(into)] alt: String,
) -> impl IntoView {
    let canvas: NodeRef<html::Canvas> = NodeRef::new();
    let shown = RwSignal::new(Shown::Loading);

    #[cfg(feature = "hydrate")]
    let view_state = {
        let state = StoredValue::new_local(gl::View::default());
        let scene = StoredValue::new_local(None::<gl::Scene>);
        leptos::task::spawn_local(async move {
            match fetch_mesh(&src, token.as_deref()).await {
                Ok(mesh) => {
                    let Some(c) = canvas.get_untracked() else {
                        return;
                    };
                    match gl::Scene::new(&c, &mesh) {
                        Ok(s) => {
                            let [w, d, h] = mesh.size;
                            shown.try_set(Shown::Ready(format!(
                                "{w:.0} × {d:.0} × {h:.0} mm (width × depth × height)"
                            )));
                            state.with_value(|v| s.draw(v));
                            scene.set_value(Some(s));
                        }
                        Err(e) => {
                            shown.try_set(Shown::Failed(e));
                        }
                    }
                }
                Err(e) => {
                    shown.try_set(Shown::Failed(e));
                }
            }
        });
        (state, scene)
    };
    #[cfg(not(feature = "hydrate"))]
    let _ = (&src, &token);

    // Applies a change to the camera and draws again.
    let turn = move |_f: &dyn Fn(&mut ViewChange)| {
        #[cfg(feature = "hydrate")]
        {
            let (state, scene) = view_state;
            state.update_value(|v| {
                let mut c = ViewChange::default();
                _f(&mut c);
                v.apply(&c);
            });
            scene.with_value(|s| {
                if let Some(s) = s {
                    state.with_value(|v| s.draw(v));
                }
            });
        }
    };
    #[cfg(feature = "hydrate")]
    let drag = StoredValue::new_local(None::<(i32, f64, f64)>);

    let label = alt.clone();
    view! {
        <div class="model-viewer relative">
            <canvas
                node_ref=canvas
                tabindex="0"
                role="img"
                aria-label=move || match shown.get() {
                    Shown::Ready(size) => format!("{label}: 3D model, {size}. Drag or use the arrow keys to turn it."),
                    _ => format!("{label}: 3D model"),
                }
                class="block aspect-[4/3] w-full cursor-grab touch-none bg-[#fff6e3] outline-offset-2 active:cursor-grabbing"
                on:pointerdown=move |_ev| {
                    #[cfg(feature = "hydrate")]
                    {
                        if let Some(c) = canvas.get_untracked() {
                            let _ = c.set_pointer_capture(_ev.pointer_id());
                        }
                        drag.set_value(Some((_ev.pointer_id(), _ev.client_x() as f64, _ev.client_y() as f64)));
                    }
                }
                on:pointermove=move |_ev| {
                    #[cfg(feature = "hydrate")]
                    if let Some((id, x, y)) = drag.get_value()
                        && id == _ev.pointer_id()
                    {
                        let (nx, ny) = (_ev.client_x() as f64, _ev.client_y() as f64);
                        drag.set_value(Some((id, nx, ny)));
                        turn(&|c| {
                            c.yaw = (nx - x) * 0.01;
                            c.pitch = (ny - y) * 0.01;
                        });
                    }
                }
                on:pointerup=move |_| {
                    #[cfg(feature = "hydrate")]
                    drag.set_value(None);
                }
                on:pointercancel=move |_| {
                    #[cfg(feature = "hydrate")]
                    drag.set_value(None);
                }
                on:wheel=move |ev| {
                    ev.prevent_default();
                    let dy = ev.delta_y();
                    turn(&|c| c.zoom = if dy > 0.0 { 1.1 } else { 1.0 / 1.1 });
                }
                on:keydown=move |ev| {
                    let step = 0.15;
                    let key = ev.key();
                    let handled = matches!(key.as_str(), "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" | "+" | "=" | "-");
                    if handled {
                        ev.prevent_default();
                        turn(&|c| match key.as_str() {
                            "ArrowLeft" => c.yaw = -step,
                            "ArrowRight" => c.yaw = step,
                            "ArrowUp" => c.pitch = -step,
                            "ArrowDown" => c.pitch = step,
                            "+" | "=" => c.zoom = 1.0 / 1.1,
                            _ => c.zoom = 1.1,
                        });
                    }
                }
            ></canvas>
            {move || match shown.get() {
                Shown::Loading => view! {
                    <p class="absolute inset-0 flex items-center justify-center p-4 text-center text-sm font-semibold">
                        {format!("Loading the 3D model ({})…", alt)}
                    </p>
                }
                .into_any(),
                Shown::Failed(e) => view! {
                    <p class="absolute inset-0 flex items-center justify-center bg-[#fff6e3] p-4 text-center text-sm font-semibold">
                        {e}
                    </p>
                }
                .into_any(),
                Shown::Ready(size) => view! {
                    <div class="flex flex-wrap items-center justify-between gap-2 border-t-2 border-[#3c1f08]/15 px-3 py-2 text-xs font-semibold">
                        <span>{size}</span>
                        <span class="flex gap-1">
                            <button type="button" class="model-viewer-button" aria-label="Zoom in" on:click=move |_| turn(&|c| c.zoom = 1.0 / 1.25)>"+"</button>
                            <button type="button" class="model-viewer-button" aria-label="Zoom out" on:click=move |_| turn(&|c| c.zoom = 1.25)>"−"</button>
                            <button type="button" class="model-viewer-button" on:click=move |_| turn(&|c| c.reset = true)>"reset view"</button>
                        </span>
                    </div>
                }
                .into_any(),
            }}
        </div>
    }
}

/// One change to the camera: turn by `yaw` and `pitch` radians, multiply the distance by `zoom`
/// (0 = no change), or go back to the starting view.
#[derive(Default)]
struct ViewChange {
    yaw: f64,
    pitch: f64,
    zoom: f64,
    reset: bool,
}

#[cfg(feature = "hydrate")]
async fn fetch_mesh(src: &str, token: Option<&str>) -> Result<crate::mesh::Mesh, String> {
    let failed = || "Couldn't load the 3D model.".to_string();
    let mut request = gloo_net::http::Request::get(src);
    if let Some(token) = token {
        request = request.header("x-order-token", token);
    }
    let response = request.send().await.map_err(|_| failed())?;
    if response.status() == 410 {
        return Err("This 3D proof was removed when the order closed.".into());
    }
    if !response.ok() {
        return Err(failed());
    }
    let bytes = response.binary().await.map_err(|_| failed())?;
    crate::mesh::decode(&bytes)
}

#[cfg(feature = "hydrate")]
mod gl {
    use super::ViewChange;
    use crate::mesh::Mesh;
    use wasm_bindgen::JsCast;
    use web_sys::{
        HtmlCanvasElement, WebGl2RenderingContext as Gl, WebGlProgram, WebGlUniformLocation,
        WebGlVertexArrayObject,
    };

    const VERTEX: &str = r#"#version 300 es
in vec3 position;
uniform mat4 model_view;
uniform mat4 projection;
out vec3 view_pos;
void main() {
  vec4 p = model_view * vec4(position, 1.0);
  view_pos = p.xyz;
  gl_Position = projection * p;
}"#;

    // Each triangle is shaded by its own facing (from the screen-space slope of its position),
    // so the mesh needs no stored normals.
    const FRAGMENT: &str = r#"#version 300 es
precision highp float;
in vec3 view_pos;
out vec4 color;
void main() {
  vec3 n = normalize(cross(dFdx(view_pos), dFdy(view_pos)));
  vec3 light = normalize(vec3(0.35, 0.55, 1.0));
  float l = 0.35 + 0.65 * abs(dot(n, light));
  color = vec4(vec3(0.80, 0.74, 0.66) * l, 1.0);
}"#;

    /// Where the camera is.
    pub struct View {
        yaw: f64,
        pitch: f64,
        distance: f64,
    }

    impl Default for View {
        fn default() -> Self {
            View {
                yaw: -0.6,
                pitch: 0.45,
                distance: 1.0,
            }
        }
    }

    impl View {
        pub(super) fn apply(&mut self, c: &ViewChange) {
            if c.reset {
                *self = View::default();
                return;
            }
            self.yaw += c.yaw;
            self.pitch = (self.pitch + c.pitch).clamp(-1.5, 1.5);
            if c.zoom > 0.0 {
                self.distance = (self.distance * c.zoom).clamp(0.3, 4.0);
            }
        }
    }

    pub struct Scene {
        gl: Gl,
        canvas: HtmlCanvasElement,
        program: WebGlProgram,
        vao: WebGlVertexArrayObject,
        count: i32,
        radius: f64,
        model_view: WebGlUniformLocation,
        projection: WebGlUniformLocation,
    }

    fn shader(gl: &Gl, kind: u32, src: &str) -> Result<web_sys::WebGlShader, String> {
        let s = gl.create_shader(kind).ok_or("no shader")?;
        gl.shader_source(&s, src);
        gl.compile_shader(&s);
        if gl
            .get_shader_parameter(&s, Gl::COMPILE_STATUS)
            .as_bool()
            .unwrap_or(false)
        {
            Ok(s)
        } else {
            Err(gl.get_shader_info_log(&s).unwrap_or_default())
        }
    }

    impl Scene {
        pub fn new(canvas: &HtmlCanvasElement, mesh: &Mesh) -> Result<Scene, String> {
            let unsupported =
                || "This browser can't show 3D models. Please try a newer browser.".to_string();
            let gl: Gl = canvas
                .get_context("webgl2")
                .ok()
                .flatten()
                .and_then(|c| c.dyn_into().ok())
                .ok_or_else(unsupported)?;
            let vs = shader(&gl, Gl::VERTEX_SHADER, VERTEX).map_err(|_| unsupported())?;
            let fs = shader(&gl, Gl::FRAGMENT_SHADER, FRAGMENT).map_err(|_| unsupported())?;
            let program = gl.create_program().ok_or_else(unsupported)?;
            gl.attach_shader(&program, &vs);
            gl.attach_shader(&program, &fs);
            gl.link_program(&program);
            if !gl
                .get_program_parameter(&program, Gl::LINK_STATUS)
                .as_bool()
                .unwrap_or(false)
            {
                return Err(unsupported());
            }
            let vao = gl.create_vertex_array().ok_or_else(unsupported)?;
            gl.bind_vertex_array(Some(&vao));
            let vbuf = gl.create_buffer().ok_or_else(unsupported)?;
            gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vbuf));
            let positions = js_sys::Float32Array::from(mesh.positions.as_slice());
            gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &positions, Gl::STATIC_DRAW);
            let loc = gl.get_attrib_location(&program, "position") as u32;
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_with_i32(loc, 3, Gl::FLOAT, false, 0, 0);
            let ibuf = gl.create_buffer().ok_or_else(unsupported)?;
            gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&ibuf));
            let indices = js_sys::Uint32Array::from(mesh.indices.as_slice());
            gl.buffer_data_with_array_buffer_view(
                Gl::ELEMENT_ARRAY_BUFFER,
                &indices,
                Gl::STATIC_DRAW,
            );
            gl.bind_vertex_array(None);
            let model_view = gl
                .get_uniform_location(&program, "model_view")
                .ok_or_else(unsupported)?;
            let projection = gl
                .get_uniform_location(&program, "projection")
                .ok_or_else(unsupported)?;
            let [w, d, h] = mesh.size;
            let radius = (((w * w + d * d + h * h) as f64).sqrt() / 2.0).max(0.5);
            Ok(Scene {
                gl,
                canvas: canvas.clone(),
                program,
                vao,
                count: mesh.indices.len() as i32,
                radius,
                model_view,
                projection,
            })
        }

        pub fn draw(&self, v: &View) {
            let gl = &self.gl;
            // Match the drawing buffer to the canvas's size on screen.
            let dpr = web_sys::window()
                .map(|w| w.device_pixel_ratio())
                .unwrap_or(1.0)
                .min(2.0);
            let cw = self.canvas.client_width().max(1) as f64;
            let ch = self.canvas.client_height().max(1) as f64;
            let (pw, ph) = ((cw * dpr).round() as u32, (ch * dpr).round() as u32);
            if self.canvas.width() != pw || self.canvas.height() != ph {
                self.canvas.set_width(pw);
                self.canvas.set_height(ph);
            }
            gl.viewport(0, 0, pw as i32, ph as i32);
            gl.clear_color(1.0, 0.965, 0.89, 1.0);
            gl.clear(Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT);
            gl.enable(Gl::DEPTH_TEST);
            gl.use_program(Some(&self.program));

            let fov = 35f64.to_radians();
            let dist = self.radius / (fov / 2.0).sin() * 1.05 * v.distance;
            let near = (dist - self.radius * 1.5).max(dist * 0.01);
            let far = dist + self.radius * 1.5;
            let proj = perspective(fov, cw / ch, near, far);
            // STL files are Z-up; the view is Y-up.
            let mv = mul(
                &translate(0.0, 0.0, -dist),
                &mul(
                    &rot_x(v.pitch),
                    &mul(&rot_y(v.yaw), &rot_x(-std::f64::consts::FRAC_PI_2)),
                ),
            );
            gl.uniform_matrix4fv_with_f32_array(Some(&self.model_view), false, &to_f32(&mv));
            gl.uniform_matrix4fv_with_f32_array(Some(&self.projection), false, &to_f32(&proj));
            gl.bind_vertex_array(Some(&self.vao));
            gl.draw_elements_with_i32(Gl::TRIANGLES, self.count, Gl::UNSIGNED_INT, 0);
            gl.bind_vertex_array(None);
        }
    }

    // 4 × 4 matrices, column-major as WebGL expects.
    type M = [f64; 16];

    fn mul(a: &M, b: &M) -> M {
        let mut r = [0.0; 16];
        for c in 0..4 {
            for row in 0..4 {
                r[c * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[c * 4 + k]).sum();
            }
        }
        r
    }

    fn translate(x: f64, y: f64, z: f64) -> M {
        [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., x, y, z, 1.]
    }

    fn rot_x(a: f64) -> M {
        let (s, c) = a.sin_cos();
        [1., 0., 0., 0., 0., c, s, 0., 0., -s, c, 0., 0., 0., 0., 1.]
    }

    fn rot_y(a: f64) -> M {
        let (s, c) = a.sin_cos();
        [c, 0., -s, 0., 0., 1., 0., 0., s, 0., c, 0., 0., 0., 0., 1.]
    }

    fn perspective(fov: f64, aspect: f64, near: f64, far: f64) -> M {
        let f = 1.0 / (fov / 2.0).tan();
        let nf = 1.0 / (near - far);
        [
            f / aspect,
            0.,
            0.,
            0.,
            0.,
            f,
            0.,
            0.,
            0.,
            0.,
            (far + near) * nf,
            -1.,
            0.,
            0.,
            2. * far * near * nf,
            0.,
        ]
    }

    fn to_f32(m: &M) -> [f32; 16] {
        m.map(|v| v as f32)
    }
}
