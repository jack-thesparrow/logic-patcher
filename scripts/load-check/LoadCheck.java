import java.io.*;
import java.lang.reflect.Method;
import java.util.List;

/**
 * Loads a .logic file with the simulator's own model classes and prints
 * the top-level identity label(s) it finds. Used by
 * scripts/verify-simulator-load.sh to prove patched files still
 * deserialize in the simulator (see docs/FORMAT.md).
 */
public class LoadCheck {
    public static void main(String[] args) throws Exception {
        Object root;
        try (ObjectInputStream ois = new ObjectInputStream(new FileInputStream(args[0]))) {
            root = ois.readObject();
        }
        System.out.println("ROOT=" + root.getClass().getName());
        Method getChildren = root.getClass().getMethod("getChildren");
        @SuppressWarnings("unchecked")
        List<Object> children = (List<Object>) getChildren.invoke(root);
        int labels = 0;
        for (Object child : children) {
            if (child.getClass().getName().endsWith("LogicLabelId")) {
                labels++;
                Method getText = child.getClass().getMethod("getLabelContents");
                System.out.println("IDENTITY_LABEL_TEXT=" + getText.invoke(child));
            }
        }
        System.out.println("TOP_LEVEL_IDENTITY_LABELS=" + labels);
        System.out.println("LOAD_OK");
    }
}
