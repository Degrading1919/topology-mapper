"""Native offline diagram editor."""

from copy import deepcopy
from dataclasses import asdict, replace
from pathlib import Path
from queue import SimpleQueue, Empty
from threading import Thread
import argparse
import json
import tkinter as tk
from tkinter import filedialog, font, messagebox, simpledialog, ttk

from topology_mapper.io import _read_text, batfish_layer1, openconfig_lldp, read_sources
from topology_mapper.model import Observation, Port, Ref, Source
from document import (COLORS, GLYPHS, atomic_text, entity_id, export_csv, export_svg,
                      import_graph, layout_positions, new_project, new_view, read_project,
                      save_project, scene, validate_glyph)
from wan import reconstruct_portable

BG, PANEL, BORDER, FG = "#0f1217", "#151a21", "#2b3440", "#dce4ee"


def decode_observation(item):
    return Observation(Port(**item["a"]), Port(**item["b"]), Ref(**item["ref"]), item["method"])


class Editor:
    def __init__(self, root):
        self.root = root
        self.project = new_project()
        self.index, self.path = 0, None
        self.offset, self.zoom = (220,150), 1.0
        self.selected = self.drag = self.link_start = None
        self.pan = None
        self.undo, self.redo = [], []
        self.dirty = self.busy = False
        self.results = SimpleQueue()
        self.tool = tk.StringVar(value="Select")
        self.algorithm = tk.StringVar(value="Grid")
        self.status = tk.StringVar()
        self.view_name = tk.StringVar()
        self.family = tk.StringVar(value=font.nametofont("TkDefaultFont").actual("family"))
        self.visibility = {key:tk.BooleanVar(value=True) for key in COLORS}
        self.outline_rows = []
        root.title("Topology Mapper · Portable")
        root.geometry("1280x760")
        root.minsize(840,520)
        style = ttk.Style(root)
        style.theme_use("clam")
        style.configure(".", background=PANEL, foreground=FG, fieldbackground=BG)
        style.configure("TButton", padding=(5,4))
        style.map("TButton", background=[("active", BORDER)])
        root.configure(bg=PANEL)
        menubar = tk.Menu(root)
        root.configure(menu=menubar)
        for title, actions in (
            ("File", [("New",self.new),("Open project…",self.open),("Save",self.save),
                      ("Save as…",lambda:self.save(True)),("Import configurations…",self.configs),
                      ("Import configuration folder…",lambda:self.configs(True)),
                      ("Import Batfish Layer 1…",lambda:self.evidence(False)),
                      ("Import OpenConfig LLDP…",lambda:self.evidence(True)),
                      ("Import graph JSON…",self.graph),("Export SVG…",lambda:self.export("svg")),
                      ("Export link CSV…",lambda:self.export("csv")),("Export graph JSON…",lambda:self.export("json"))]),
            ("Edit", [("Undo",self.do_undo),("Redo",lambda:self.do_undo(True)),("Edit selection…",self.edit),
                      ("Pin or unpin",self.pin),("Duplicate",self.duplicate),("Delete",self.delete),
                      ("Import vector icon…",self.icon)]),
            ("View", [("New view…",self.add_view),("Fit diagram",self.fit),("Findings",self.findings)])):
            menu = tk.Menu(menubar, tearoff=False)
            for label, action in actions:
                menu.add_command(label=label, command=lambda a=action:self.safe(a))
            menubar.add_cascade(label=title, menu=menu)
        bar = ttk.Frame(root, padding=5)
        bar.pack(fill="x")
        for label in ("Select","Pan","Device","Link","Note","Boundary","Group"):
            ttk.Radiobutton(bar,text=label,variable=self.tool,value=label).pack(side="left",padx=4)
        ttk.Combobox(bar,textvariable=self.algorithm,values=("Grid","Hierarchy","Circle"),
                     width=10,state="readonly").pack(side="left",padx=(14,3))
        ttk.Button(bar,text="Layout",command=self.layout).pack(side="left")
        ttk.Button(bar,text="Fit",command=self.fit).pack(side="left",padx=4)
        self.views = ttk.Combobox(bar,textvariable=self.view_name,state="readonly",width=15)
        self.views.pack(side="right")
        self.views.bind("<<ComboboxSelected>>",self.switch_view)
        pane=ttk.Panedwindow(root,orient="horizontal")
        pane.pack(fill="both",expand=True)
        left,right=ttk.Frame(pane,padding=7),ttk.Frame(pane,padding=7)
        self.canvas=tk.Canvas(pane,bg=BG,highlightthickness=0)
        pane.add(left,weight=0)
        pane.add(self.canvas,weight=4)
        pane.add(right,weight=0)
        ttk.Label(left,text="MODEL").pack(anchor="w")
        self.query=tk.StringVar()
        ttk.Entry(left,textvariable=self.query,width=19).pack(fill="x",pady=5)
        self.query.trace_add("write",lambda *_:self.refresh_outline())
        self.outline=tk.Listbox(left,width=19,height=15,bg=BG,fg=FG,highlightthickness=0,
                                selectbackground="#344259",exportselection=False)
        self.outline.pack(fill="both",expand=True)
        self.outline.bind("<<ListboxSelect>>",self.outline_pick)
        ttk.Label(left,text="LAYERS").pack(anchor="w",pady=(10,3))
        for name,var in self.visibility.items():
            ttk.Checkbutton(left,text=name.upper(),variable=var,command=self.toggle_layer).pack(anchor="w")
        ttk.Label(right,text="INSPECTOR").pack(anchor="w")
        self.inspector=tk.Text(right,bg=BG,fg=FG,width=34,wrap="word",relief="flat",
                               font="TkFixedFont",state="disabled")
        self.inspector.pack(fill="both",expand=True,pady=5)
        ttk.Button(right,text="Edit selection",command=lambda:self.safe(self.edit)).pack(fill="x")
        self.routing=ttk.Combobox(right,values=("Orthogonal","Direct","Curve"),state="readonly")
        self.routing.pack(fill="x",pady=4)
        self.routing.bind("<<ComboboxSelected>>",self.change_route)
        self.fonts=ttk.Combobox(right,textvariable=self.family,state="readonly",
                                values=sorted(set(font.families(root))))
        self.fonts.pack(fill="x")
        self.fonts.bind("<<ComboboxSelected>>",lambda _:self.render())
        ttk.Button(right,text="Findings",command=self.findings).pack(fill="x",pady=4)
        ttk.Label(root,textvariable=self.status,padding=(7,3)).pack(fill="x")
        for event, action in (("<Button-1>",self.press),("<B1-Motion>",self.motion),
                              ("<ButtonRelease-1>",self.release),("<Double-Button-1>",lambda _:self.safe(self.edit)),
                              ("<MouseWheel>",self.wheel),("<Button-4>",self.wheel),("<Button-5>",self.wheel),
                              ("<Configure>",lambda _:self.render())):
            self.canvas.bind(event,action)
        for event, action in (("<Control-s>",self.save),("<Control-o>",self.open),("<Control-z>",self.do_undo),
                              ("<Control-y>",lambda:self.do_undo(True)),("<Control-d>",self.duplicate)):
            root.bind(event,lambda _,a=action:self.safe(a))
        self.canvas.bind("<Delete>",lambda _:self.delete())
        root.protocol("WM_DELETE_WINDOW",self.close)
        root.after(75,self.poll)
        self.refresh()

    @property
    def view(self):
        return self.project["views"][self.index]

    def safe(self, action):
        try:
            return action()
        except (OSError, ValueError, KeyError, TypeError, tk.TclError) as error:
            messagebox.showerror("Topology Mapper",str(error),parent=self.root)
            return False

    def checkpoint(self):
        self.undo.append(deepcopy(self.project))
        del self.undo[:-12]
        self.redo.clear()
        self.dirty=True

    def do_undo(self, redo=False):
        source,dest=(self.redo,self.undo) if redo else (self.undo,self.redo)
        if source:
            dest.append(self.project)
            self.project=source.pop()
            self.index=min(self.index,len(self.project["views"])-1)
            self.selected=None
            self.dirty=True
            self.refresh()

    def refresh_outline(self):
        query=self.query.get().casefold()
        self.outline_rows=[key for key,n in sorted(self.project["nodes"].items(),
                                                  key=lambda item:item[1]["label"].casefold())
                           if query in n["label"].casefold()]
        self.outline.delete(0,"end")
        for key in self.outline_rows:
            self.outline.insert("end",self.project["nodes"][key]["label"])

    def refresh(self):
        self.views.configure(values=[view["name"] for view in self.project["views"]])
        self.views.current(self.index)
        for key,var in self.visibility.items():
            var.set(key not in self.view["hidden"])
        self.refresh_outline()
        self.inspect()
        self.render()

    def inspect(self):
        item=self.project["nodes"].get(self.selected) or self.project["edges"].get(self.selected)
        content="Select an object to inspect its facts and evidence."
        if item:
            content=json.dumps(item,ensure_ascii=False,indent=2)
            snippets=[]
            lines={s["name"]:s["text"].splitlines() for s in self.project["sources"]}
            for ref in item.get("refs",()):
                row=ref.get("line")
                source=ref.get("source")
                if isinstance(row,int) and 0 < row <= len(lines.get(source,())):
                    snippets.append(f'{source}:{row}\n{lines[source][row-1]}')
            if snippets:
                content += "\n\n" + "\n\n".join(snippets)
        self.inspector.configure(state="normal")
        self.inspector.delete("1.0","end")
        self.inspector.insert("1.0",content)
        self.inspector.configure(state="disabled")
        self.routing.set(item.get("route") or self.view["route"] if item else self.view["route"])

    def outline_pick(self,_):
        if self.outline.curselection():
            self.selected=self.outline_rows[self.outline.curselection()[0]]
            self.inspect()
            self.render()

    def screen(self,point):
        x,y=point
        return x*self.zoom+self.offset[0],y*self.zoom+self.offset[1]

    def world(self,x,y):
        return (x-self.offset[0])/self.zoom,(y-self.offset[1])/self.zoom

    def render(self):
        c=self.canvas
        c.delete("all")
        width,height=c.winfo_width(),c.winfo_height()
        step=max(24,int(32*self.zoom))
        for x in range(int(self.offset[0])%step,width,step):
            for y in range(int(self.offset[1])%step,height,step):
                c.create_line(x,y,x+1,y,fill=BORDER)
        nodes,pos=self.project["nodes"],self.view["positions"]
        face=(self.family.get(),max(7,min(23,round(10*self.zoom))))
        for key,(x,y) in pos.items():
            n=nodes.get(key)
            if not n or n["kind"] not in {"group","boundary"}:
                continue
            w,h=n.get("size",[200,130])
            a,b=self.screen((x,y)),self.screen((x+w,y+h))
            c.create_rectangle(*a,*b,fill="#17202b",outline="#6aa7ff" if key==self.selected else BORDER,
                               dash=(6,3),tags=(key,))
            c.create_text(a[0]+9,a[1]+13,text=n["label"],fill="#a6b4c6",anchor="w",font=face,tags=(key,))
        for key,e,points,smooth in scene(self.project,self.view):
            points=[self.screen(point) for point in points]
            c.create_line(*[v for point in points for v in point],fill=COLORS[e["layer"]],
                          width=3 if key==self.selected else 2, smooth="raw" if smooth else False,
                          dash=(6,4) if e["status"] in {"candidate","ambiguous","unresolved"} else (),
                          arrow="last" if e.get("directed") else "none",tags=(key,))
            if e.get("label"):
                x,y=points[len(points)//2]
                c.create_text(x+7,y-12,text=e["label"],fill=FG,font=face,tags=(key,))
        for key,point in pos.items():
            n=nodes.get(key)
            if not n or n["kind"] in {"group","boundary"}:
                continue
            x,y=self.screen(point)
            if not (-140<=x<=width+140 and -70<=y<=height+70):
                continue
            radius=18*self.zoom
            border="#6aa7ff" if key in (self.selected,self.link_start) else BORDER
            if n["kind"]=="device":
                c.create_rectangle(x-radius,y-radius,x+radius,y+radius,fill="#253244",
                                   outline=border,width=2,tags=(key,))
                icon=n.get("icon")
                glyph=self.project["glyphs"].get(icon) or GLYPHS.get(icon,GLYPHS["Router"])
                for line in glyph:
                    c.create_line(*[coord for u,v in line for coord in
                                     (x+(u-18)*self.zoom,y+(v-18)*self.zoom)],fill=FG,width=1.5,tags=(key,))
            c.create_text(x,y+(radius+12 if n["kind"]=="device" else 0),text=n["label"],
                          fill="#e8b23a" if n["kind"]=="note" else FG,font=face,tags=(key,))
        self.status.set(f'Offline   |   {len(nodes)} objects   {len(self.project["edges"])} links   '
                        f'{len(self.project["diagnostics"])} findings   |   {self.zoom:.0%}'
                        + ("   |   Importing…" if self.busy else "   |   Unsaved" if self.dirty else ""))

    def pick(self,x,y):
        for canvas_id in reversed(self.canvas.find_overlapping(x-4,y-4,x+4,y+4)):
            tags=self.canvas.gettags(canvas_id)
            if tags:
                return tags[0]
        return None

    def press(self,event):
        self.canvas.focus_set()
        key=self.pick(event.x,event.y)
        tool=self.tool.get()
        if tool=="Pan":
            self.pan=(event.x,event.y,*self.offset)
            return
        if tool in {"Device","Note","Boundary","Group"}:
            label=simpledialog.askstring(tool,"Name or annotation",parent=self.root)
            if label:
                self.checkpoint()
                key=entity_id()
                self.project["nodes"][key]={"label":label,"kind":tool.lower(),"origin":"manual","icon":"Router"}
                self.view["positions"][key]=self.world(event.x,event.y)
                self.selected=key
                self.refresh()
            return
        if tool=="Link":
            if key in self.project["nodes"] and key != self.link_start:
                if self.link_start in self.project["nodes"]:
                    a,b=self.link_start,key
                    self.checkpoint()
                    edge=entity_id()
                    self.project["edges"][edge]={"a":a,"b":b,"layer":"manual","status":"asserted","origin":"manual"}
                    self.selected=edge
                    self.link_start=None
                    self.refresh()
                else:
                    self.link_start=key
                    self.render()
            return
        self.selected=key
        if key in self.view["positions"] and key not in self.view["pinned"]:
            x,y=self.world(event.x,event.y)
            u,v=self.view["positions"][key]
            self.drag=(key,x-u,y-v,False)
        self.inspect()
        self.render()

    def motion(self,event):
        if self.pan:
            x,y,u,v=self.pan
            self.offset=(u+event.x-x,v+event.y-y)
            self.render()
        elif self.drag:
            key,dx,dy,moved=self.drag
            if not moved:
                self.checkpoint()
                self.drag=(key,dx,dy,True)
            x,y=self.world(event.x,event.y)
            self.view["positions"][key]=(x-dx,y-dy)
            self.render()

    def release(self,_):
        self.drag=self.pan=None

    def wheel(self,event):
        x,y=self.world(event.x,event.y)
        up=event.num==4 or event.delta>0
        self.zoom=max(.15,min(3,self.zoom*(1.125 if up else 1/1.125)))
        self.offset=(event.x-x*self.zoom,event.y-y*self.zoom)
        self.render()

    def fit(self):
        points=self.view["positions"].values()
        if points:
            xs,ys=zip(*points)
            self.zoom=max(.15,min(1.4,(self.canvas.winfo_width()-100)/max(1,max(xs)-min(xs)),
                                     (self.canvas.winfo_height()-100)/max(1,max(ys)-min(ys))))
            self.offset=(50-min(xs)*self.zoom,50-min(ys)*self.zoom)
        self.render()

    def layout(self):
        self.checkpoint()
        self.place(False)
        self.fit()

    def place(self,missing_only):
        positions=layout_positions(self.project["nodes"],self.project["edges"].values(),self.algorithm.get())
        for key,point in positions.items():
            if key not in self.view["pinned"] and (not missing_only or key not in self.view["positions"]):
                if not missing_only and self.project["nodes"][key]["kind"] in {"boundary","group","note"}:
                    continue
                self.view["positions"][key]=point

    def switch_view(self,_):
        self.index=self.views.current()
        self.selected=self.link_start=None
        self.refresh()
        self.fit()

    def add_view(self):
        label=simpledialog.askstring("View","Name",parent=self.root)
        if label:
            self.checkpoint()
            view=new_view(label)
            view["positions"]=deepcopy(self.view["positions"])
            self.project["views"].append(view)
            self.index=len(self.project["views"])-1
            self.refresh()

    def toggle_layer(self):
        self.checkpoint()
        self.view["hidden"]=[key for key,var in self.visibility.items() if not var.get()]
        self.render()

    def change_route(self,_):
        self.checkpoint()
        selected=self.project["edges"].get(self.selected)
        if selected:
            selected["route"]=self.routing.get()
        else:
            self.view["route"]=self.routing.get()
        self.render()

    def edit(self):
        item=self.project["nodes"].get(self.selected) or self.project["edges"].get(self.selected)
        if not item:
            return
        if self.selected in self.project["nodes"] and item["kind"]=="device":
            prompt="Label and optional icon, separated by |\n"+", ".join([*GLYPHS,*self.project["glyphs"]])
            initial=item["label"]+" | "+item.get("icon","Router")
        elif item.get("kind") in {"boundary","group"}:
            prompt="Label | width | height"
            initial=item["label"]+" | "+" | ".join(map(str,item.get("size",[200,130])))
        else:
            prompt,initial="Label",item.get("label","")
        value=simpledialog.askstring("Edit",prompt,initialvalue=initial,parent=self.root)
        if value is not None:
            parts=[part.strip() for part in value.split("|")]
            size=[float(part) for part in parts[1:]] if item.get("kind") in {"boundary","group"} else []
            if size and (len(size)!=2 or not all(1 <= v <= 100000 for v in size)):
                raise ValueError("Width and height must be between 1 and 100,000.")
            self.checkpoint()
            item["label"]=parts[0]
            if size:
                item["size"]=size
            if len(parts)>1 and item.get("kind")=="device" and parts[1] in (GLYPHS | self.project["glyphs"]):
                item["icon"]=parts[1]
            self.refresh()

    def icon(self):
        path=filedialog.askopenfilename(filetypes=[("Vector icon JSON","*.json")],parent=self.root)
        if path:
            icon=json.loads(Path(path).read_text(encoding="utf-8-sig"))
            validate_glyph(icon["name"],icon["strokes"])
            self.checkpoint()
            self.project["glyphs"][icon["name"]]=icon["strokes"]
            n=self.project["nodes"].get(self.selected)
            if n and n["kind"]=="device":
                n["icon"]=icon["name"]
            self.refresh()

    def pin(self):
        if self.selected in self.view["positions"]:
            self.checkpoint()
            pins=self.view["pinned"]
            if self.selected in pins:
                pins.remove(self.selected)
            else:
                pins.append(self.selected)
            self.render()

    def duplicate(self):
        key=self.selected
        if key in self.project["nodes"] and key in self.view["positions"]:
            self.checkpoint()
            copy=entity_id()
            self.project["nodes"][copy]={**deepcopy(self.project["nodes"][key]),"origin":"manual"}
            x,y=self.view["positions"][key]
            self.view["positions"][copy]=(x+45,y+45)
            self.selected=copy
            self.refresh()

    def delete(self):
        key=self.selected
        if key is None:
            return
        self.checkpoint()
        self.project["nodes"].pop(key,None)
        self.project["edges"]={i:e for i,e in self.project["edges"].items()
                               if i!=key and key not in (e["a"],e["b"])}
        for view in self.project["views"]:
            view["positions"].pop(key,None)
            if key in view["pinned"]:
                view["pinned"].remove(key)
        self.selected=self.link_start=None
        self.refresh()

    def confirm(self):
        if self.busy:
            messagebox.showinfo("Import running","Wait for the active import to finish.",parent=self.root)
            return False
        if self.dirty:
            answer=messagebox.askyesnocancel("Unsaved changes","Save this project before continuing?",parent=self.root)
            return answer is False or (answer is True and self.safe(self.save) is True)
        return True

    def new(self):
        if self.confirm():
            self.reset(new_project(),None)

    def close(self):
        if self.confirm():
            self.root.destroy()

    def reset(self,project,path):
        self.project,self.path=project,path
        self.index,self.selected,self.link_start=0,None,None
        self.undo.clear()
        self.redo.clear()
        self.dirty=False
        self.refresh()
        self.fit()

    def open(self):
        if self.confirm():
            path=filedialog.askopenfilename(filetypes=[("Portable project","*.json")],parent=self.root)
            if path:
                self.reset(read_project(path),path)

    def save(self,as_new=False):
        path=self.path
        if not path or as_new:
            path=filedialog.asksaveasfilename(defaultextension=".json",parent=self.root)
        if not path:
            return False
        save_project(path,self.project)
        self.path,self.dirty=path,False
        self.render()
        return True

    def configs(self,folder=False):
        if self.busy:
            return
        chosen=(filedialog.askdirectory(parent=self.root),) if folder else filedialog.askopenfilenames(parent=self.root)
        paths=[Path(p) for p in chosen if p]
        if paths:
            site=simpledialog.askstring("Routing scope","Site name (optional)",parent=self.root)
            if site is not None:
                self.start_import(paths,site)

    def evidence(self,lldp):
        if self.busy:
            return
        path=filedialog.askopenfilename(filetypes=[("Evidence JSON","*.json")],parent=self.root)
        if path:
            device=simpledialog.askstring("LLDP","Local device hostname",parent=self.root) if lldp else ""
            if device is not None:
                evidence=Source(Path(path).name,_read_text(Path(path)))
                rows=openconfig_lldp(evidence,device) if lldp else batfish_layer1(evidence)
                self.start_import([], "", rows)

    def start_import(self,paths,site,extra=()):
        self.busy=True
        existing=list(self.project["sources"])
        observations=[decode_observation(item) for item in self.project["observations"]]
        self.render()
        def worker():
            try:
                sources={item["name"]:Source(**item) for item in existing}
                for path in paths:
                    for source in read_sources(path,site=site):
                        identifier=f"{path.resolve()}::{source.name}"
                        sources[identifier]=replace(source,name=identifier)
                obs=[*observations,*extra]
                result=reconstruct_portable(list(sources.values()),obs).to_dict()
                self.results.put((result,[asdict(s) for s in sources.values()],[asdict(o) for o in obs]))
            except Exception as error:
                self.results.put(error)
        Thread(target=worker,daemon=True).start()

    def poll(self):
        try:
            result=self.results.get_nowait()
        except Empty:
            pass
        else:
            self.busy=False
            if isinstance(result,Exception):
                messagebox.showerror("Import failed",str(result),parent=self.root)
            else:
                graph,sources,observations=result
                self.checkpoint()
                import_graph(self.project,graph)
                self.project["sources"],self.project["observations"]=sources,observations
                self.place(True)
                self.refresh()
                self.fit()
        self.root.after(75,self.poll)

    def graph(self):
        path=filedialog.askopenfilename(filetypes=[("Evidence graph JSON","*.json")],parent=self.root)
        if path:
            data=json.loads(Path(path).read_text(encoding="utf-8-sig"))
            candidate=deepcopy(self.project)
            if data.get("schema_version")!=1:
                raise ValueError("Expected Python evidence graph schema 1.")
            import_graph(candidate,data)
            self.checkpoint()
            self.project=candidate
            self.place(True)
            self.refresh()
            self.fit()

    def findings(self):
        panel=tk.Toplevel(self.root)
        panel.title("Findings and unresolved evidence")
        panel.geometry("760x430")
        report=tk.Text(panel,bg=BG,fg=FG,wrap="word",font="TkFixedFont")
        report.pack(fill="both",expand=True)
        for item in self.project["diagnostics"]:
            refs=", ".join(f'{r["source"]}:{r.get("line") or r.get("pointer") or "—"}' for r in item["refs"])
            report.insert("end",f'{item["code"]}\n{item["detail"]}\n{refs}\n\n')
        report.configure(state="disabled")

    def export(self,kind):
        path=filedialog.asksaveasfilename(defaultextension="."+kind,parent=self.root)
        if path:
            if kind=="svg":
                export_svg(path,self.project,self.view,self.family.get())
            elif kind=="csv":
                export_csv(path,self.project)
            elif self.project["sources"]:
                graph=reconstruct_portable([Source(**row) for row in self.project["sources"]],
                                           [decode_observation(row) for row in self.project["observations"]])
                atomic_text(path,lambda out:out.write(graph.to_json()))
            else:
                raise ValueError("Import configuration sources to export an evidence graph.")


def main():
    parser=argparse.ArgumentParser(description="Offline Topology Mapper portable edition")
    parser.add_argument("configs",nargs="*",type=Path,help="Configuration files or folders")
    parser.add_argument("--site",default="")
    parser.add_argument("--graph",action="store_true",help="Write an evidence graph without opening Tk")
    parser.add_argument("--output","-o",type=Path)
    parser.add_argument("--batfish-layer1",type=Path)
    parser.add_argument("--lldp",action="append",nargs=2,metavar=("DEVICE","FILE"),default=[])
    args=parser.parse_args()
    if args.graph:
        sources=[Source(f"{path.resolve()}::{source.name}",source.text,source.format,source.site,source.input_digest)
                 for path in args.configs for source in read_sources(path,site=args.site)]
        observations = batfish_layer1(Source(str(args.batfish_layer1),_read_text(args.batfish_layer1))) if args.batfish_layer1 else []
        for device,path in args.lldp:
            observations.extend(openconfig_lldp(Source(path,_read_text(Path(path))),device))
        result=reconstruct_portable(sources,observations).to_json()
        if args.output:
            atomic_text(args.output,lambda out:out.write(result+"\n"))
        else:
            print(result)
        return
    root=tk.Tk()
    editor=Editor(root)
    if args.configs:
        editor.start_import(args.configs,args.site)
    root.mainloop()


if __name__ == "__main__":
    main()
