import com.google.inject.Guice;
import com.google.inject.Injector;
import net.sf.openrocket.document.OpenRocketDocument;
import net.sf.openrocket.document.Simulation;
import net.sf.openrocket.file.GeneralRocketLoader;
import net.sf.openrocket.file.GeneralRocketSaver;
import net.sf.openrocket.document.StorageOptions;
import net.sf.openrocket.startup.GuiModule;
import net.sf.openrocket.plugin.PluginModule;
import net.sf.openrocket.startup.Application;
import java.io.File;

/** Re-run every simulation in a .ork and save it with the flight data. */
public class RunSims {
    public static void main(String[] a) throws Exception {
        GuiModule gui = new GuiModule();
        Injector inj = Guice.createInjector(gui, new PluginModule());
        Application.setInjector(inj);
        gui.startLoader();
        OpenRocketDocument doc = new GeneralRocketLoader(new File(a[0])).load();
        for (Simulation s : doc.getSimulations()) {
            try {
                s.simulate();
                System.out.println("ran " + s.getName() + " maxMach " + s.getSimulatedData().getMaxMachNumber());
            } catch (Exception e) {
                System.out.println("failed " + s.getName() + ": " + e);
            }
        }
        StorageOptions opts = doc.getDefaultStorageOptions();
        opts.setSaveSimulationData(true);
        new GeneralRocketSaver().save(new File(a[1]), doc, opts);
    }
}
