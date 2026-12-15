// Called only by "Leer copia con Illustrator". Both paths are private temporary files.
// Keep the original document and any open Illustrator artwork untouched.
(function (input, output) {
    var previous = app.documents.length ? app.activeDocument : null;
    var interaction = app.userInteractionLevel;
    var copy = null;
    try {
        app.userInteractionLevel = UserInteractionLevel.DONTDISPLAYALERTS;
        var source = new File(input);
        var target = new File(output);
        if (!source.exists || target.exists) throw new Error("Archivos temporales no válidos.");
        var opened = app.open(source);
        if (!opened || opened.fullName.fsName !== source.fsName) {
            throw new Error("No se pudo identificar la copia de trabajo.");
        }
        copy = opened;
        for (var i = 0; i < copy.layers.length; ++i) {
            var layer = copy.layers[i];
            if (/(^|[^a-z])(troquel|tq|dieline)([^a-z]|$)/i.test(layer.name)) {
                layer.locked = false;
                layer.visible = true;
                layer.printable = true;
            }
        }
        var options = new PDFSaveOptions();
        options.compatibility = PDFCompatibility.ACROBAT7;
        options.acrobatLayers = true;
        options.preserveEditability = false;
        options.viewAfterSaving = false;
        copy.saveAs(target, options);
    } finally {
        try {
            if (copy) copy.close(SaveOptions.DONOTSAVECHANGES);
        } finally {
            app.userInteractionLevel = interaction;
            if (previous) previous.activate();
        }
    }
    return "OK";
})(__INPUT__, __OUTPUT__);
